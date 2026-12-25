//! Shared file metadata stamps and racy-clean verification guards.
//!
//! All file-change caches in the engine compare one of these stamps instead of
//! re-reading bytes. The racy rule mirrors git's "racy clean" guard: a file
//! modified or changed within one second of the verification instant may still
//! be rewritten inside the same timestamp tick with the same length.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Compact metadata signature used by readiness/tick cache guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileSig {
    pub dev: u64,
    pub ino: u64,
    pub len: u64,
    pub mtime: (i64, i64),
    pub ctime: (i64, i64),
    pub mode: u32,
}

impl FileSig {
    pub fn read(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Self {
                dev: metadata.dev(),
                ino: metadata.ino(),
                len: metadata.len(),
                mtime: (metadata.mtime(), metadata.mtime_nsec()),
                ctime: (metadata.ctime(), metadata.ctime_nsec()),
                mode: metadata.mode(),
            })
        }
        #[cfg(not(unix))]
        {
            Some(Self {
                dev: 0,
                ino: 0,
                len: metadata.len(),
                mtime: (0, 0),
                ctime: (0, 0),
                mode: 0,
            })
        }
    }
}

/// Read a metadata signature, returning `None` when the path cannot be read.
pub fn file_sig(path: &Path) -> Option<FileSig> {
    FileSig::read(path)
}

/// File metadata stamp shared by all cache/reuse guards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileStamp {
    Missing,
    NotRegular,
    Present {
        len: u64,
        modified: SystemTime,
        dev: u64,
        ino: u64,
        mtime: (i64, i64),
        ctime: (i64, i64),
        mode: u32,
        uid: u32,
        links: u64,
        readonly: bool,
    },
}

impl FileStamp {
    /// Build a `Present` stamp from already-read metadata.
    pub fn from_metadata(metadata: &std::fs::Metadata) -> std::io::Result<Self> {
        let modified = metadata.modified()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Ok(Self::Present {
                len: metadata.len(),
                modified,
                dev: metadata.dev(),
                ino: metadata.ino(),
                mtime: (metadata.mtime(), metadata.mtime_nsec()),
                ctime: (metadata.ctime(), metadata.ctime_nsec()),
                mode: metadata.mode(),
                uid: metadata.uid(),
                links: metadata.nlink(),
                readonly: metadata.permissions().readonly(),
            })
        }
        #[cfg(not(unix))]
        {
            Ok(Self::Present {
                len: metadata.len(),
                modified,
                dev: 0,
                ino: 0,
                mtime: (0, 0),
                ctime: (0, 0),
                mode: 0,
                uid: 0,
                links: 1,
                readonly: metadata.permissions().readonly(),
            })
        }
    }

    /// Follow symlinks and map `NotFound` to `Missing`; other errors propagate.
    pub fn read(path: &Path) -> std::io::Result<Self> {
        match std::fs::metadata(path) {
            Ok(metadata) => Self::from_metadata(&metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::Missing),
            Err(error) => Err(error),
        }
    }

    /// Strict metadata stamp: any error (including `NotFound`) propagates.
    pub fn stat(path: &Path) -> std::io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        Self::from_metadata(&metadata)
    }

    /// No-follow regular-file stamp; symlinks and non-regular entries map to
    /// `NotRegular`, missing entries to `Missing`.
    pub fn read_no_follow(path: &Path) -> Self {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::Missing,
            Err(_) => return Self::NotRegular,
        };
        if !metadata.file_type().is_file() {
            return Self::NotRegular;
        }
        Self::from_metadata(&metadata).unwrap_or(Self::NotRegular)
    }

    pub fn is_present(&self) -> bool {
        matches!(self, Self::Present { .. })
    }

    pub fn len(&self) -> Option<u64> {
        match self {
            Self::Present { len, .. } => Some(*len),
            _ => None,
        }
    }

    /// Racy-clean check. Non-present stamps are never trusted as evidence.
    pub fn racy(&self, verified_at: i64) -> bool {
        is_racy(self, verified_at)
    }
}

/// Shared racy-clean guard (git "racy" rule).
pub fn is_racy(stamp: &FileStamp, verified_at: i64) -> bool {
    let FileStamp::Present {
        modified,
        ctime,
        ..
    } = stamp
    else {
        return true;
    };
    let modified_secs = modified
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(i64::MAX);
    if modified_secs >= verified_at - 1 {
        return true;
    }
    #[cfg(unix)]
    if ctime.0 >= verified_at - 1 {
        return true;
    }
    false
}
