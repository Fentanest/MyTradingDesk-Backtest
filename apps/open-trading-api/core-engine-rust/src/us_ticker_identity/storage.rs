//! Shared file primitives for the two independent identity stores.

use crate::backfill_util::{create_parent, sync_parent};
use anyhow::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn lock_exclusive(path: &Path, gid: Option<libc::gid_t>) -> Result<File> {
    create_parent(path)?;
    let file = open_lock_file(path, gid)?;
    // The returned open file description owns the lock until it is dropped.
    loop {
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(file);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error.into());
        }
    }
}

fn open_lock_file(path: &Path, gid: Option<libc::gid_t>) -> Result<File> {
    // Existing locks may belong to another UID (for example WTS running as
    // root). Open them read-only so flock works without touching their mode.
    let open_existing = || -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
    };
    match open_existing() {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(libc::O_NOFOLLOW)
                .mode(0o660)
                .open(path)
            {
                Ok(file) => {
                    secure_new(&file, gid, 0o660)?;
                    Ok(file)
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    Ok(open_existing()?)
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(error) => Err(error.into()),
    }
}

fn secure_new(file: &File, gid: Option<libc::gid_t>, mode: u32) -> Result<()> {
    let metadata = file.metadata()?;
    if let Some(gid) = gid.filter(|&gid| gid != metadata.gid()) {
        if unsafe { libc::fchown(file.as_raw_fd(), libc::uid_t::MAX, gid) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    if metadata.mode() & 0o777 != mode {
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

pub(super) fn publish(path: &Path, bytes: &[u8], gid: Option<libc::gid_t>) -> Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let temporary = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o640)
        .open(&temporary)?;
    let result = (|| {
        secure_new(&file, gid, 0o640)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        sync_parent(path)
    })();
    if result.is_err() && temporary.exists() {
        fs::remove_file(&temporary)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::us_ticker_identity::tests::TempRoot;
    use std::os::unix::fs::symlink;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn lock_exclusive_accepts_readonly_existing_lock_without_chmod() {
        let temp = TempRoot::new();
        let path = temp.0.join("diagnostics/.sec-egress-rate.lock");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).unwrap();

        let held = lock_exclusive(&path, None).unwrap();
        assert_eq!(mode(&path), 0o440);

        let second = OpenOptions::new().read(true).open(&path).unwrap();
        let rc = unsafe { libc::flock(second.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        assert_eq!(rc, -1);
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(libc::EWOULDBLOCK)
        );
        drop(held);
    }

    #[test]
    fn lock_exclusive_creates_new_lock_with_0660_and_rejects_symlink() {
        let temp = TempRoot::new();
        let path = temp.0.join("diagnostics/.sec-egress-rate.lock");
        let held = lock_exclusive(&path, None).unwrap();
        assert_eq!(mode(&path), 0o660);
        drop(held);

        let link = temp.0.join("diagnostics/.sec-egress-rate.symlink.lock");
        let target = temp.0.join("diagnostics/target");
        fs::write(&target, b"").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&target, &link).unwrap();
        assert!(lock_exclusive(&link, None).is_err());
        assert_eq!(mode(&target), 0o640);
    }

    #[test]
    fn mutation_control_readwrite_open_fails_on_readonly_lock() {
        let temp = TempRoot::new();
        let path = temp.0.join("diagnostics/.sec-egress-rate.lock");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).unwrap();

        let error = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}
