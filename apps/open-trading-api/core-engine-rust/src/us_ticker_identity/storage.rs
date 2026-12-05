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
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o640)
        .open(path)?;
    secure(&file, gid)?;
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

fn secure(file: &File, gid: Option<libc::gid_t>) -> Result<()> {
    let metadata = file.metadata()?;
    if let Some(gid) = gid.filter(|&gid| gid != metadata.gid()) {
        if unsafe { libc::fchown(file.as_raw_fd(), libc::uid_t::MAX, gid) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    if metadata.mode() & 0o777 != 0o640 {
        file.set_permissions(fs::Permissions::from_mode(0o640))?;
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
        secure(&file, gid)?;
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
