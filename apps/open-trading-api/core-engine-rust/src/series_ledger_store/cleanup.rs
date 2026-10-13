//! Explicit cleanup for M2-owned transient files. Cleanup is never a namespace
//! scan: the caller supplies one exact owned path, an intent is synced first,
//! and unlink revalidates dev/inode/size. Candidate, active, pinned metadata,
//! legacy temporaries, links, and unknown names cannot enter this API.

use super::{
    format::{encode, sha, strict_value},
    paths::{AtomicMode, Dir, FileIdentity},
    Caps, ErrorKind, Result, StoreError,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CleanupIntent {
    pub version: u32,
    pub path: String,
    pub dev: u64,
    pub inode: u64,
    pub bytes: u64,
    pub sha256: String,
}

fn allowed(path: &str) -> Result<()> {
    super::paths::components(path)?;
    if !path.starts_with("transient/owned/") || path.ends_with('/') {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "cleanup accepts only transient/owned files",
        ));
    }
    Ok(())
}

fn intent_path(intent: &CleanupIntent) -> Result<String> {
    Ok(format!(
        "transient/cleanup-intents/{}.json",
        sha(&encode(intent)?)
    ))
}

pub fn prepare_and_unlink(namespace: &Dir, path: &str, uid: u32, caps: &Caps) -> Result<bool> {
    allowed(path)?;
    let raw = match namespace.read(path, uid, caps.max_coordinate_bytes) {
        Ok(raw) => raw,
        Err(error) if error.is_not_found() => return Ok(false),
        Err(error) => return Err(error),
    };
    let intent = CleanupIntent {
        version: 1,
        path: path.into(),
        dev: raw.dev,
        inode: raw.inode,
        bytes: raw.bytes.len() as u64,
        sha256: raw.sha256,
    };
    let intent_bytes = encode(&intent)?;
    namespace.atomic_write(
        &intent_path(&intent)?,
        &intent_bytes,
        uid,
        AtomicMode::Replace,
        true,
    )?;
    namespace.unlink_inode(
        path,
        FileIdentity {
            dev: intent.dev,
            inode: intent.inode,
            bytes: intent.bytes,
        },
        uid,
    )
}

pub fn resume(namespace: &Dir, intent_reference: &str, uid: u32, caps: &Caps) -> Result<bool> {
    if !intent_reference.starts_with("transient/cleanup-intents/")
        || !intent_reference.ends_with(".json")
    {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "cleanup intent reference",
        ));
    }
    let raw = namespace.read(intent_reference, uid, caps.max_metadata_root_bytes)?;
    let (value, _) = strict_value(&raw.bytes, caps.max_hot_transient_bytes)?;
    let intent: CleanupIntent = serde_json::from_value(value)
        .map_err(|error| StoreError::new(ErrorKind::InvalidFormat, error.to_string()))?;
    if intent.version != 1 || intent_path(&intent)? != intent_reference {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "cleanup intent digest/version",
        ));
    }
    allowed(&intent.path)?;
    match namespace.read(&intent.path, uid, caps.max_coordinate_bytes) {
        Ok(current) => {
            if current.dev != intent.dev
                || current.inode != intent.inode
                || current.bytes.len() as u64 != intent.bytes
                || current.sha256 != intent.sha256
            {
                return Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    "cleanup target changed after intent",
                ));
            }
        }
        Err(error) if error.is_not_found() => return Ok(false),
        Err(error) => return Err(error),
    }
    namespace.unlink_inode(
        &intent.path,
        FileIdentity {
            dev: intent.dev,
            inode: intent.inode,
            bytes: intent.bytes,
        },
        uid,
    )
}
