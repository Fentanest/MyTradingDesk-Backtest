//! Dirfd-relative, no-follow storage primitives. Reads hash the bytes obtained
//! from one opened FD. Writes create a private file, sync it, atomically rename,
//! then sync the parent. Every pre-rename error and unwind removes that exact
//! temporary inode; post-rename parent-sync failure remains explicitly unknown.

use super::{format, ErrorKind, Result, StoreError};
use std::{
    ffi::{CStr, CString},
    fs::{File, Metadata},
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd, RawFd},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

pub const NAMESPACE: &str = "candle-ingestion/series-ledger-v2";
pub const LEGACY: &str = "candle-ingestion/series-date-ledger.json";
#[cfg(test)]
thread_local! { pub(crate) static READ_FAULT:std::cell::RefCell<Option<(String,i32)>>=const { std::cell::RefCell::new(None) }; }
#[derive(Clone, Debug)]
pub struct Dir(pub(crate) Arc<File>);
#[derive(Debug)]
pub struct ReadFile {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub dev: u64,
    pub inode: u64,
    pub stamp: FileStamp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub dev: u64,
    pub inode: u64,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: i64,
    pub ctime: i64,
    pub ctime_nsec: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicMode {
    CreateOnly,
    Replace,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    pub dev: u64,
    pub inode: u64,
    pub bytes: u64,
}
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
fn cstr(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| StoreError::new(ErrorKind::InvalidPath, "NUL path"))
}
pub fn components(path: &str) -> Result<Vec<&str>> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(StoreError::new(ErrorKind::InvalidPath, path));
    }
    let parts: Vec<_> = path.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err(StoreError::new(ErrorKind::InvalidPath, path));
    }
    Ok(parts)
}
fn opened(fd: RawFd, operation: &str) -> Result<File> {
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ELOOP) || e.raw_os_error() == Some(libc::ENOTDIR) {
            return Err(StoreError::new(
                ErrorKind::InvalidPath,
                format!("{operation}: {e}"),
            ));
        }
        return Err(StoreError::storage(operation, e));
    }
    // SAFETY: a successful openat/open returned this newly owned descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}
impl Dir {
    pub fn open_root(path: &Path) -> Result<Self> {
        Self::root_components(path, false)
    }
    /// Startup may create a missing root, but never through a symlink that
    /// open_owner would later reject. mkdirat follows only already checked FDs.
    pub(crate) fn create_root(path: &Path) -> Result<Self> {
        Self::root_components(path, true)
    }
    fn root_components(path: &Path, create: bool) -> Result<Self> {
        if !path.is_absolute() {
            return Err(StoreError::new(
                ErrorKind::InvalidPath,
                "data root must be absolute",
            ));
        }
        let slash = cstr("/")?;
        let mut dir = Self(Arc::new(opened(
            unsafe {
                libc::open(
                    slash.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            },
            "root /",
        )?));
        for part in path.components() {
            match part {
                Component::RootDir => {}
                // A configured absolute root may retain ../ after cwd binding.
                // Resolve it from the actual opened directory, never by textual
                // cancellation (which would hide an earlier symlink component).
                // Stored metadata/payload refs still reject every parent token.
                Component::ParentDir => {
                    let parent = cstr("..")?;
                    dir = Self(Arc::new(opened(
                        unsafe {
                            libc::openat(
                                dir.0.as_raw_fd(),
                                parent.as_ptr(),
                                libc::O_RDONLY
                                    | libc::O_DIRECTORY
                                    | libc::O_NOFOLLOW
                                    | libc::O_CLOEXEC,
                            )
                        },
                        "root parent",
                    )?));
                }
                Component::Normal(s) => {
                    let s = s
                        .to_str()
                        .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "nonUTF8 root"))?;
                    dir = dir.child(s, create)?;
                }
                _ => return Err(StoreError::new(ErrorKind::InvalidPath, "non-normal root")),
            }
        }
        Ok(dir)
    }
    pub fn identity(&self) -> Result<(u64, u64)> {
        let m = self
            .0
            .metadata()
            .map_err(|e| StoreError::storage("dir fstat", e))?;
        Ok((m.dev(), m.ino()))
    }
    pub fn child(&self, name: &str, create: bool) -> Result<Self> {
        if components(name)?.len() != 1 {
            return Err(StoreError::new(ErrorKind::InvalidPath, "child component"));
        }
        let c = cstr(name)?;
        if create {
            let rc = unsafe { libc::mkdirat(self.0.as_raw_fd(), c.as_ptr(), 0o700) };
            if rc < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(StoreError::storage("mkdirat", e));
                }
            }
        }
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        Ok(Self(Arc::new(opened(fd, name)?)))
    }
    pub fn descend(&self, path: &str, create: bool) -> Result<Self> {
        let mut d = self.clone();
        for p in components(path)? {
            d = d.child(p, create)?;
        }
        Ok(d)
    }
    pub fn exists(&self, path: &str) -> Result<bool> {
        let (parent, name) = match self.parent(path) {
            Ok(value) => value,
            Err(error) if error.is_not_found() => return Ok(false),
            Err(error) => return Err(error),
        };
        parent.entry_exists(&name)
    }
    pub(crate) fn parent(&self, path: &str) -> Result<(Self, String)> {
        let parts = components(path)?;
        let mut d = self.clone();
        for p in &parts[..parts.len() - 1] {
            d = d.child(p, false)?;
        }
        Ok((d, parts.last().unwrap().to_string()))
    }
    pub fn regular(&self, path: &str, uid: u32, write_create: bool) -> Result<File> {
        let (parent, name) = self.parent(path)?;
        let c = cstr(&name)?;
        let flags = if write_create {
            libc::O_RDWR | libc::O_CREAT
        } else {
            libc::O_RDONLY
        };
        let fd = unsafe {
            libc::openat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                0o600,
            )
        };
        let f = opened(fd, path)?;
        check_regular(
            &f.metadata().map_err(|e| StoreError::storage("fstat", e))?,
            uid,
        )?;
        Ok(f)
    }
    /// Like `regular(.., false)` for read paths, but tolerates a file that an
    /// atomic `renameat` replacement unlinked between `openat` and `fstat`
    /// (`nlink == 0`): returns `Ok(None)` so the caller re-opens the new
    /// generation. Hardlinks (`nlink > 1`), foreign uids and non-regular files
    /// are still rejected immediately.
    fn regular_for_read(&self, path: &str, uid: u32) -> Result<Option<File>> {
        let (parent, name) = self.parent(path)?;
        let c = cstr(&name)?;
        let fd = unsafe {
            libc::openat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                0o600,
            )
        };
        let f = opened(fd, path)?;
        let m = f.metadata().map_err(|e| StoreError::storage("fstat", e))?;
        if !m.is_file() || m.uid() != uid || m.nlink() > 1 {
            return Err(StoreError::new(
                ErrorKind::OwnerMismatch,
                "regular file/effective uid/nlink=1 required",
            ));
        }
        if m.nlink() == 0 {
            return Ok(None);
        }
        Ok(Some(f))
    }
    pub fn read(&self, path: &str, uid: u32, cap: usize) -> Result<ReadFile> {
        #[cfg(test)]
        READ_TRACE.with(|reads| reads.borrow_mut().push(path.to_owned()));
        #[cfg(test)]
        if let Some(errno) = READ_FAULT.with(|f| {
            f.borrow()
                .as_ref()
                .filter(|(p, _)| p == path)
                .map(|(_, e)| *e)
        }) {
            return Err(StoreError::storage(
                path,
                std::io::Error::from_raw_os_error(errno),
            ));
        }
        for _ in 0..READ_REPLACE_RETRIES {
            if let Some(r) = self.read_attempt(path, uid, cap)? {
                return Ok(r);
            }
            std::thread::yield_now();
        }
        Err(StoreError::new(
            ErrorKind::GenerationBusy,
            "file replaced during read",
        ))
    }
    /// One read attempt; `Ok(None)` means the file was atomically replaced
    /// (unlinked, `nlink == 0`) while being read and the caller may retry.
    fn read_attempt(&self, path: &str, uid: u32, cap: usize) -> Result<Option<ReadFile>> {
        let Some(f) = self.regular_for_read(path, uid)? else {
            return Ok(None);
        };
        let before = f
            .metadata()
            .map_err(|e| StoreError::storage("fstat before", e))?;
        if before.len() > cap as u64 {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                format!("file cap: {path}"),
            ));
        }
        let mut bytes = Vec::with_capacity((before.len() as usize).min(cap));
        crate::boot_recovery_metrics::CountRead { inner: &f, source: crate::boot_recovery_metrics::Source::Metadata }.take((cap as u64).saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| StoreError::storage(path, e))?;
        if bytes.len() > cap {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                format!("file cap: {path}"),
            ));
        }
        let after = f
            .metadata()
            .map_err(|e| StoreError::storage("fstat after", e))?;
        let content_same = before.dev() == after.dev()
            && before.ino() == after.ino()
            && before.len() == after.len()
            && before.mtime() == after.mtime()
            && before.mtime_nsec() == after.mtime_nsec()
            && bytes.len() as u64 == before.len();
        let ctime_same =
            before.ctime() == after.ctime() && before.ctime_nsec() == after.ctime_nsec();
        if content_same && !ctime_same && after.nlink() == 0 {
            // Only the unlink of an atomic replacement bumped ctime.
            return Ok(None);
        }
        if !content_same || !ctime_same {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "file changed during read",
            ));
        }
        Ok(Some(ReadFile {
            sha256: format::sha(&bytes),
            bytes,
            dev: before.dev(),
            inode: before.ino(),
            stamp: FileStamp {
                dev: before.dev(),
                inode: before.ino(),
                len: before.len(),
                mtime: before.mtime(),
                mtime_nsec: before.mtime_nsec(),
                ctime: before.ctime(),
                ctime_nsec: before.ctime_nsec(),
            },
        }))
    }
    /// One no-follow `fstatat` of a regular file under this dirfd. Same
    /// owner/nlink/cap rules as `read`, without reading content. Honors
    /// READ_FAULT but is not recorded in READ_TRACE (no content read).
    pub fn stat_regular(&self, path: &str, uid: u32, cap: usize) -> Result<FileStamp> {
        #[cfg(test)]
        if let Some(errno) = READ_FAULT.with(|f| {
            f.borrow()
                .as_ref()
                .filter(|(p, _)| p == path)
                .map(|(_, e)| *e)
        }) {
            return Err(StoreError::storage(
                path,
                std::io::Error::from_raw_os_error(errno),
            ));
        }
        let (parent, name) = self.parent(path)?;
        let c = cstr(&name)?;
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        let rc = unsafe {
            libc::fstatat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                st.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc != 0 {
            return Err(StoreError::storage(path, std::io::Error::last_os_error()));
        }
        // SAFETY: fstatat returned 0, so the stat buffer is initialized.
        let st = unsafe { st.assume_init() };
        if (st.st_mode & libc::S_IFMT) != libc::S_IFREG || st.st_uid != uid || st.st_nlink != 1 {
            return Err(StoreError::new(
                ErrorKind::OwnerMismatch,
                "regular file/effective uid/nlink=1 required",
            ));
        }
        if st.st_size < 0 || (st.st_size as u64) > cap as u64 {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                format!("file cap: {path}"),
            ));
        }
        Ok(FileStamp {
            dev: st.st_dev as u64,
            inode: st.st_ino as u64,
            len: st.st_size as u64,
            mtime: st.st_mtime as i64,
            mtime_nsec: st.st_mtime_nsec as i64,
            ctime: st.st_ctime as i64,
            ctime_nsec: st.st_ctime_nsec as i64,
        })
    }
    /// Hash a regular file under this dirfd using a fixed 8 KiB stack buffer
    /// without retaining the file bytes in memory. Preserves O_NOFOLLOW, uid,
    /// cap, and pre/post-read race checks identical to `read`.
    pub fn sha256_streaming(&self, path: &str, uid: u32, cap: usize) -> Result<String> {
        #[cfg(test)]
        READ_TRACE.with(|reads| reads.borrow_mut().push(path.to_owned()));
        #[cfg(test)]
        if let Some(errno) = READ_FAULT.with(|f| {
            f.borrow()
                .as_ref()
                .filter(|(p, _)| p == path)
                .map(|(_, e)| *e)
        }) {
            return Err(StoreError::storage(
                path,
                std::io::Error::from_raw_os_error(errno),
            ));
        }
        for _ in 0..READ_REPLACE_RETRIES {
            if let Some(h) = self.sha256_attempt(path, uid, cap)? {
                return Ok(h);
            }
            std::thread::yield_now();
        }
        Err(StoreError::new(
            ErrorKind::GenerationBusy,
            "file replaced during read",
        ))
    }
    /// One hash attempt; `Ok(None)` means the file was atomically replaced
    /// (unlinked, `nlink == 0`) before it could be read and may be retried.
    fn sha256_attempt(&self, path: &str, uid: u32, cap: usize) -> Result<Option<String>> {
        let Some(f) = self.regular_for_read(path, uid)? else {
            return Ok(None);
        };
        let before = f
            .metadata()
            .map_err(|e| StoreError::storage("fstat before", e))?;
        if before.len() > cap as u64 {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                format!("file cap: {path}"),
            ));
        }
        use sha2::{Digest, Sha256};
        let mut reader = crate::boot_recovery_metrics::CountRead {
            inner: &f,
            source: crate::boot_recovery_metrics::Source::Metadata,
        }
        .take((cap as u64).saturating_add(1));
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 65536];
        let mut total = 0usize;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| StoreError::storage(path, e))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n);
            if total > cap {
                return Err(StoreError::new(
                    ErrorKind::CapacityExceeded,
                    format!("file cap: {path}"),
                ));
            }
            hasher.update(&buf[..n]);
        }
        let after = f
            .metadata()
            .map_err(|e| StoreError::storage("fstat after", e))?;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.len() != after.len()
            || before.mtime() != after.mtime()
            || before.mtime_nsec() != after.mtime_nsec()
            || total as u64 != before.len()
        {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "file changed during read",
            ));
        }
        Ok(Some(hex::encode(hasher.finalize())))
    }
    pub fn entry_exists(&self, name: &str) -> Result<bool> {
        let c = cstr(name)?;
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        let rc = unsafe {
            libc::fstatat(
                self.0.as_raw_fd(),
                c.as_ptr(),
                st.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc == 0 {
            return Ok(true);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(false)
        } else {
            Err(StoreError::storage("fstatat existence", e))
        }
    }
    pub fn sync(&self) -> Result<()> {
        count_fsync();
        self.0
            .sync_all()
            .map_err(|e| StoreError::storage("sync directory", e))
    }

    /// Re-establish durability after an interrupted publication, including newly
    /// created directory ancestors. All components remain dirfd/no-follow bound.
    pub(crate) fn sync_file_chain(&self, path: &str, uid: u32) -> Result<()> {
        count_fsync();
        self.regular(path, uid, false)?
            .sync_all()
            .map_err(|e| StoreError::storage("sync publication file", e))?;
        let parts = components(path)?;
        let mut dirs = vec![self.clone()];
        for part in &parts[..parts.len() - 1] {
            dirs.push(dirs.last().unwrap().child(part, false)?);
        }
        maybe_fault("parent_fsync", path)?;
        for dir in dirs.iter().rev() {
            dir.sync()?;
        }
        Ok(())
    }

    /// Names in one explicitly selected directory. Callers must supply a cap;
    /// this is never a recursive canonical-shard walk.
    pub fn names(&self, cap: usize) -> Result<Vec<String>> {
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                cstr(".")?.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        let f = opened(fd, "list directory")?;
        use std::os::fd::IntoRawFd;
        let raw = f.into_raw_fd();
        let dp = unsafe { libc::fdopendir(raw) };
        if dp.is_null() {
            unsafe { libc::close(raw) };
            return Err(StoreError::storage(
                "fdopendir",
                std::io::Error::last_os_error(),
            ));
        }
        struct Guard(*mut libc::DIR);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { libc::closedir(self.0) };
            }
        }
        let _guard = Guard(dp);
        let mut out = Vec::new();
        loop {
            unsafe { *libc::__errno_location() = 0 };
            let ent = unsafe { libc::readdir(dp) };
            if ent.is_null() {
                let e = std::io::Error::last_os_error();
                if e.raw_os_error() != Some(0) {
                    return Err(StoreError::storage("readdir", e));
                }
                break;
            }
            let raw_name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) }.to_bytes();
            if raw_name == b"." || raw_name == b".." {
                continue;
            }
            let name = std::str::from_utf8(raw_name)
                .map_err(|_| StoreError::new(ErrorKind::InvalidPath, "nonUTF8 entry"))?;
            components(name)?;
            out.push(name.to_owned());
            if out.len() > cap {
                return Err(StoreError::new(
                    ErrorKind::CapacityExceeded,
                    "directory entry cap",
                ));
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn atomic_write(
        &self,
        path: &str,
        bytes: &[u8],
        uid: u32,
        mode: AtomicMode,
        create_parents: bool,
    ) -> Result<FileIdentity> {
        self.atomic_write_with(path, uid, mode, create_parents, bytes.len(), |file| {
            file.write_all(bytes)
        })
    }

    pub fn atomic_write_with(
        &self,
        path: &str,
        uid: u32,
        mode: AtomicMode,
        create_parents: bool,
        max_bytes: usize,
        write: impl FnOnce(&mut File) -> std::io::Result<()>,
    ) -> Result<FileIdentity> {
        self.atomic_write_inner(path, uid, mode, create_parents, max_bytes, true, write)
    }

    /// Like `atomic_write`, but the temporary file is fsynced and renamed
    /// without syncing any directory. The caller MUST follow with
    /// `sync_dirs_of` covering this path before relying on durability.
    pub(crate) fn atomic_write_deferred_dirs(
        &self,
        path: &str,
        bytes: &[u8],
        uid: u32,
        mode: AtomicMode,
        create_parents: bool,
    ) -> Result<FileIdentity> {
        self.atomic_write_inner(path, uid, mode, create_parents, bytes.len(), false, |file| {
            file.write_all(bytes)
        })
    }

    /// Fsync file data of an already-existing file (collision/resume path).
    pub(crate) fn sync_file(&self, path: &str, uid: u32) -> Result<()> {
        count_fsync();
        self.regular(path, uid, false)?
            .sync_all()
            .map_err(|e| StoreError::storage("sync publication file", e))
    }

    /// Fsync every directory on the chains of `paths` (including the
    /// namespace root) exactly once, deepest first. `parent_fsync` fault
    /// injection still fires once per path.
    pub(crate) fn sync_dirs_of(&self, paths: &[&str]) -> Result<()> {
        for path in paths {
            maybe_fault("parent_fsync", path)?;
        }
        let mut unique: Vec<Vec<&str>> = Vec::new();
        for path in paths {
            let parts = components(path)?;
            for depth in 0..parts.len() {
                let prefix = parts[..depth].to_vec();
                if !unique.contains(&prefix) {
                    unique.push(prefix);
                }
            }
        }
        unique.sort_by_key(|prefix| std::cmp::Reverse(prefix.len()));
        for prefix in unique {
            if prefix.is_empty() {
                self.sync()?;
            } else {
                self.descend(&prefix.join("/"), false)?.sync()?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn atomic_write_inner(
        &self,
        path: &str,
        uid: u32,
        mode: AtomicMode,
        create_parents: bool,
        max_bytes: usize,
        sync_parent: bool,
        write: impl FnOnce(&mut File) -> std::io::Result<()>,
    ) -> Result<FileIdentity> {
        let parts = components(path)?;
        let mut parent = self.clone();
        for part in &parts[..parts.len() - 1] {
            parent = parent.child(part, create_parents)?;
        }
        let target = parts.last().unwrap().to_string();
        let temp = format!(
            ".{target}.m2-{}-{}.tmp",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        );
        maybe_fault("create", path)?;
        let fd = unsafe {
            libc::openat(
                parent.0.as_raw_fd(),
                cstr(&temp)?.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        let file = opened(fd, "create atomic temporary")?;
        check_regular(
            &file
                .metadata()
                .map_err(|e| StoreError::storage("temporary fstat", e))?,
            uid,
        )?;
        struct TempGuard {
            dir: Dir,
            name: CString,
            armed: bool,
        }
        impl Drop for TempGuard {
            fn drop(&mut self) {
                if self.armed {
                    unsafe {
                        libc::unlinkat(self.dir.0.as_raw_fd(), self.name.as_ptr(), 0);
                    }
                }
            }
        }
        let mut guard = TempGuard {
            dir: parent.clone(),
            name: cstr(&temp)?,
            armed: true,
        };
        let mut file = file;
        maybe_fault("write", path)?;
        write(&mut file).map_err(|e| StoreError::storage("write atomic temporary", e))?;
        let metadata = file
            .metadata()
            .map_err(|e| StoreError::storage("temporary fstat", e))?;
        if metadata.len() > max_bytes as u64 {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                format!("write cap: {path}"),
            ));
        }
        maybe_fault("file_fsync", path)?;
        count_fsync();
        file.sync_all()
            .map_err(|e| StoreError::storage("sync atomic temporary", e))?;
        drop(file);
        maybe_fault("rename", path)?;
        let source = cstr(&temp)?;
        let destination = cstr(&target)?;
        let rc = match mode {
            AtomicMode::Replace => unsafe {
                libc::renameat(
                    parent.0.as_raw_fd(),
                    source.as_ptr(),
                    parent.0.as_raw_fd(),
                    destination.as_ptr(),
                )
            },
            AtomicMode::CreateOnly => unsafe {
                libc::syscall(
                    libc::SYS_renameat2,
                    parent.0.as_raw_fd(),
                    source.as_ptr(),
                    parent.0.as_raw_fd(),
                    destination.as_ptr(),
                    libc::RENAME_NOREPLACE,
                ) as i32
            },
        };
        if rc < 0 {
            return Err(StoreError::storage(
                "rename atomic temporary",
                std::io::Error::last_os_error(),
            ));
        }
        guard.armed = false;
        if sync_parent {
            maybe_fault("parent_fsync", path)?;
            count_fsync();
            parent
                .0
                .sync_all()
                .map_err(|e| StoreError::storage("sync published parent", e))?;
        }
        let final_file = parent.regular(&target, uid, false)?;
        let m = final_file
            .metadata()
            .map_err(|e| StoreError::storage("published fstat", e))?;
        Ok(FileIdentity {
            dev: m.dev(),
            inode: m.ino(),
            bytes: m.len(),
        })
    }

    /// Atomically move one private directory into this directory tree. Both
    /// parents are synced. EXDEV is returned rather than copied.
    pub fn install_directory_from(
        &self,
        source_parent: &Dir,
        source_name: &str,
        destination_parent: &str,
        destination_name: &str,
    ) -> Result<()> {
        if components(source_name)?.len() != 1 || components(destination_name)?.len() != 1 {
            return Err(StoreError::new(
                ErrorKind::InvalidPath,
                "directory install name",
            ));
        }
        let destination = self.descend(destination_parent, true)?;
        if source_parent.identity()?.0 != destination.identity()?.0 {
            return Err(StoreError::new(
                ErrorKind::InvalidPath,
                "candidate and namespace are on different filesystems",
            ));
        }
        let rc = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                source_parent.0.as_raw_fd(),
                cstr(source_name)?.as_ptr(),
                destination.0.as_raw_fd(),
                cstr(destination_name)?.as_ptr(),
                libc::RENAME_NOREPLACE,
            ) as i32
        };
        if rc < 0 {
            return Err(StoreError::storage(
                "install candidate directory",
                std::io::Error::last_os_error(),
            ));
        }
        source_parent.sync()?;
        destination.sync()
    }

    pub fn unlink_inode(&self, path: &str, expected: FileIdentity, uid: u32) -> Result<bool> {
        let (parent, name) = self.parent(path)?;
        let file = match parent.regular(&name, uid, false) {
            Ok(file) => file,
            Err(error) if error.is_not_found() => return Ok(false),
            Err(error) => return Err(error),
        };
        let metadata = file
            .metadata()
            .map_err(|e| StoreError::storage("cleanup fstat", e))?;
        if metadata.dev() != expected.dev
            || metadata.ino() != expected.inode
            || metadata.len() != expected.bytes
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "cleanup inode changed",
            ));
        }
        drop(file);
        if unsafe { libc::unlinkat(parent.0.as_raw_fd(), cstr(&name)?.as_ptr(), 0) } < 0 {
            return Err(StoreError::storage(
                "cleanup unlink",
                std::io::Error::last_os_error(),
            ));
        }
        parent.sync()?;
        Ok(true)
    }
    /// Only the owner installation shell counts as empty. Return immediately on
    /// any other entry; never recursively visit epochs/candidate/canonical files.
    pub fn owner_shell_only(&self) -> Result<bool> {
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                cstr(".")?.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        let f = opened(fd, "list namespace")?;
        use std::os::fd::IntoRawFd;
        let raw = f.into_raw_fd();
        let dp = unsafe { libc::fdopendir(raw) };
        if dp.is_null() {
            unsafe { libc::close(raw) };
            return Err(StoreError::storage(
                "fdopendir",
                std::io::Error::last_os_error(),
            ));
        }
        struct Guard(*mut libc::DIR);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { libc::closedir(self.0) };
            }
        }
        let _guard = Guard(dp);
        loop {
            unsafe { *libc::__errno_location() = 0 };
            let ent = unsafe { libc::readdir(dp) };
            if ent.is_null() {
                let e = std::io::Error::last_os_error();
                if e.raw_os_error() != Some(0) {
                    return Err(StoreError::storage("readdir", e));
                }
                return Ok(true);
            }
            let name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) }.to_bytes();
            if ![b".".as_slice(), b"..", b"OWNER.lock", b"OWNER.json"].contains(&name) {
                return Ok(false);
            }
        }
    }
    pub(crate) fn create_owner_manifest(&self, bytes: &[u8]) -> Result<()> {
        self.atomic_write(
            "OWNER.json",
            bytes,
            unsafe { libc::geteuid() },
            AtomicMode::CreateOnly,
            false,
        )?;
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static FSYNC_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[inline]
fn count_fsync() {
    #[cfg(test)]
    FSYNC_COUNT.with(|c| c.set(c.get() + 1));
}

fn maybe_fault(stage: &str, path: &str) -> Result<()> {
    #[cfg(test)]
    if WRITE_FAULT.with(|fault| {
        fault
            .borrow()
            .as_ref()
            .is_some_and(|(wanted_stage, wanted_path)| {
                wanted_stage == stage && (wanted_path.is_empty() || path.contains(wanted_path))
            })
    }) {
        return Err(StoreError::storage(
            format!("injected {stage}"),
            std::io::Error::from_raw_os_error(libc::EIO),
        ));
    }
    if std::env::var("M2_FAULT_ATOMIC_STAGE").ok().as_deref() == Some(stage)
        && std::env::var("M2_FAULT_ATOMIC_PATH")
            .map(|needle| needle.is_empty() || path.contains(&needle))
            .unwrap_or(true)
    {
        return Err(StoreError::storage(
            format!("injected {stage}"),
            std::io::Error::from_raw_os_error(libc::EIO),
        ));
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub(crate) static READ_TRACE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static WRITE_FAULT: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}
const READ_REPLACE_RETRIES: usize = 4;
fn check_regular(m: &Metadata, uid: u32) -> Result<()> {
    if !m.is_file() || m.uid() != uid || m.nlink() != 1 {
        return Err(StoreError::new(
            ErrorKind::OwnerMismatch,
            "regular file/effective uid/nlink=1 required",
        ));
    }
    Ok(())
}
pub fn root_ref(epoch: &str, generation: u64) -> String {
    format!("epochs/{epoch}/metadata/roots/{generation}.json")
}
pub fn page_ref(epoch: &str, bucket: &str, sha: &str) -> String {
    format!("epochs/{epoch}/metadata/pages/{bucket}/{sha}.json")
}
pub fn payload_ref(epoch: &str, store_ref: &str) -> String {
    let h = format::sha(store_ref.as_bytes());
    payload_ref_from_hash(epoch, &h)
}
pub fn payload_ref_from_hash(epoch: &str, hash: &str) -> String {
    format!("epochs/{epoch}/series/{}/{}.json", &hash[..2], hash)
}
