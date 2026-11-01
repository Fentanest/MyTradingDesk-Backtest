//! Case-bound offline release. No recovery, online writer, pending clear, or
//! success cache. Only this dispatcher can mint OfflineRelease; its owner and
//! generation lease survive the last receipt fsync.
use super::{
    format, owner,
    paths::{self, Dir},
    reader, Caps, ErrorKind, StoreHandle,
};
use crate::{candle_audit, candle_authority as authority};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::CString,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
};

const PAUSE: &str = "candle-ingestion/collectors-paused.json";
const CAP: usize = 8 * 1024 * 1024;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Identity {
    dev: u64,
    ino: u64,
}
impl Identity {
    fn dir(d: &Dir) -> Result<Self> {
        let (dev, ino) = d.identity()?;
        Ok(Self { dev, ino })
    }
    fn file(f: &File) -> Result<Self> {
        let m = f.metadata()?;
        Ok(Self {
            dev: m.dev(),
            ino: m.ino(),
        })
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Marker {
    schema: String,
    version: u32,
    coordinate: String,
    epoch: String,
    tx_id: String,
    expected_sha: String,
    error_class: String,
    source_kind: String,
    observed_at: String,
    cycle_id: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    root_realpath: PathBuf,
    root: Identity,
    namespace: Identity,
    owner_lock: Identity,
    owner_sha256: String,
    installation_id: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    coordinate: String,
    restore_files: Vec<String>,
    marker: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Preserved {
    original_path: String,
    path: String,
    bytes: u64,
    sha256: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordRef {
    path: String,
    sha256: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PreservationComplete {
    record: RecordRef,
    completed_at: String,
    executor: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RestoreFile {
    source: String,
    destination: String,
    bytes: u64,
    sha256: String,
    before_sha256: Option<String>,
    reference_proof_id: Option<String>,
    affected_coordinates: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    version: u32,
    case_id: String,
    executor: String,
    approval_ref: String,
    approved_at: String,
    approval_scope: Scope,
    target: Target,
    target_revision: String,
    execution_revision: String,
    tool_sha256: String,
    revision_evidence: RecordRef,
    error_log: RecordRef,
    marker: Marker,
    marker_identity: Identity,
    marker_sha256: String,
    case_dir_realpath: PathBuf,
    case_dir: Identity,
    preservation: Vec<Preserved>,
    absent_originals: Vec<String>,
    preservation_complete: PreservationComplete,
    restore_files: Vec<RestoreFile>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Dry,
    Apply,
    Restore,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Dry => "dry-run",
            Self::Apply => "apply",
            Self::Restore => "restore-only",
        }
    }
}
struct Args {
    root: PathBuf,
    coordinate: String,
    manifest: PathBuf,
    sha: String,
    receipt: PathBuf,
    mode: Mode,
    restore: Option<String>,
}
fn canonical(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.to_str().is_some(),
        "absolute UTF-8 path required"
    );
    ensure!(
        std::fs::canonicalize(path)?.as_os_str() == path.as_os_str(),
        "canonical path required"
    );
    Dir::open_root(path)?;
    Ok(())
}
fn parse(raw: impl IntoIterator<Item = String>) -> Result<Args> {
    let mut raw = raw.into_iter();
    let mut values = BTreeMap::new();
    let mut mode = Mode::Dry;
    while let Some(flag) = raw.next() {
        ensure!(!values.contains_key(&flag), "duplicate option {flag}");
        let value = match flag.as_str() {
            "--apply" | "--restore-only" => {
                ensure!(mode == Mode::Dry, "mutually exclusive modes");
                mode = if flag == "--apply" {
                    Mode::Apply
                } else {
                    Mode::Restore
                };
                String::new()
            }
            "--data-root" | "--coordinate" | "--manifest" | "--manifest-sha256"
            | "--receipt-out" | "--restore-file" => raw
                .next()
                .filter(|s| !s.starts_with("--"))
                .context("missing option value")?,
            _ => anyhow::bail!("unknown option {flag}"),
        };
        values.insert(flag, value);
    }
    let required = |k: &str| -> Result<String> {
        Ok(values
            .get(k)
            .filter(|s| !s.is_empty())
            .with_context(|| format!("missing {k}"))?
            .clone())
    };
    let root = PathBuf::from(required("--data-root")?);
    canonical(&root)?;
    let coordinate = required("--coordinate")?;
    paths::components(&coordinate)?;
    ensure!(
        !coordinate.contains(['*', '?', '[', ']', ',']) && coordinate.ends_with(".csv"),
        "single canonical coordinate required"
    );
    let sha = required("--manifest-sha256")?;
    ensure!(crate::candle_csv::is_hash(&sha), "manifest digest");
    let restore = values.get("--restore-file").cloned();
    ensure!(
        (mode == Mode::Restore) == restore.is_some(),
        "restore-file requires restore-only"
    );
    if let Some(path) = &restore {
        paths::components(path)?;
    }
    let manifest = PathBuf::from(required("--manifest")?);
    let receipt = PathBuf::from(required("--receipt-out")?);
    ensure!(
        manifest.is_absolute() && receipt.is_absolute(),
        "absolute case paths required"
    );
    Ok(Args {
        root,
        coordinate,
        manifest,
        sha,
        receipt,
        mode,
        restore,
    })
}
#[derive(Debug)]
struct Exit {
    code: i32,
    detail: String,
}
impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.detail)
    }
}
impl std::error::Error for Exit {}
fn binding(ok: bool, detail: &str) -> Result<()> {
    if !ok {
        return Err(Exit {
            code: 12,
            detail: detail.into(),
        }
        .into());
    }
    Ok(())
}
fn absolute_file(path: &Path, uid: u32) -> Result<File> {
    let parent = path.parent().context("file parent")?;
    canonical(parent)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("file name")?;
    Ok(Dir::open_root(parent)?.regular(name, uid, false)?)
}
#[derive(Debug, PartialEq, Eq)]
struct Hashed {
    identity: Identity,
    sha256: String,
    bytes: u64,
}
fn hashed(mut file: File) -> Result<Hashed> {
    let before = authority::evidence_stamp(&file)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        bytes += n as u64;
    }
    ensure!(
        before == authority::evidence_stamp(&file)? && bytes == before.2,
        "file changed while hashing"
    );
    Ok(Hashed {
        identity: Identity {
            dev: before.0,
            ino: before.1,
        },
        sha256: hex::encode(hash.finalize()),
        bytes,
    })
}
fn read_json<T: for<'de> Deserialize<'de>>(
    file: File,
    cap: usize,
    expected: &str,
) -> Result<(T, String)> {
    ensure!(file.metadata()?.len() <= cap as u64, "JSON capacity");
    let before = authority::evidence_stamp(&file)?;
    let mut bytes = Vec::new();
    (&file).take(cap as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= cap
            && bytes.len() as u64 == before.2
            && before == authority::evidence_stamp(&file)?,
        "JSON changed"
    );
    let sha = format::sha(&bytes);
    binding(sha == expected, "approved JSON digest mismatch")?;
    let parsed = serde_json::from_slice(&bytes).map_err(|e| Exit {
        code: 12,
        detail: format!("approved JSON schema: {e}"),
    })?;
    Ok((parsed, sha))
}
fn relative<'a>(base: &Path, path: &'a Path) -> Result<&'a str> {
    let r = path
        .strip_prefix(base)?
        .to_str()
        .context("case path UTF8")?;
    paths::components(r)?;
    Ok(r)
}
/// Also compare every actual ancestor inode: textual prefix alone cannot
/// reject an alias to the root. Bind mounts are separately attested by operator.
fn outside(path: &Path, root: &Identity) -> Result<()> {
    canonical(path)?;
    for ancestor in path.ancestors() {
        binding(
            Identity::dir(&Dir::open_root(ancestor)?)? != *root,
            "case/output aliases data root",
        )?;
    }
    Ok(())
}
fn marker_path(c: &str) -> String {
    format!("{c}.recovery-conflict")
}
// No constructor outside this module. The OS owner was acquired in this
// process before any receipt/temp/root write; the lease remains pinned here.
pub(crate) struct OfflineRelease {
    h: Arc<StoreHandle>,
    manifest: Manifest,
    pause: Hashed,
    case: Dir,
    _memory: owner::Ticket,
    _lease: owner::SharedLease,
    _maintenance: crate::candle_store::collection_gate::Writer,
}
impl OfflineRelease {
    pub(crate) fn handle(&self) -> &Arc<StoreHandle> {
        &self.h
    }
    pub(crate) fn coordinate(&self) -> &str {
        &self.manifest.marker.coordinate
    }
    pub(crate) fn check_controls(&self) -> Result<()> {
        let h = &self.h;
        let m = &self.manifest;
        let current = Dir::open_root(&m.target.root_realpath)?;
        binding(
            Identity::dir(&current)? == m.target.root
                && Identity::dir(&current.descend(paths::NAMESPACE, false)?)? == m.target.namespace,
            "approved root/namespace replaced",
        )?;
        binding(
            Identity::dir(&h.root)? == m.target.root
                && Identity::dir(&h.namespace)? == m.target.namespace,
            "root/namespace identity",
        )?;
        binding(
            Identity::file(&h.namespace.regular("OWNER.lock", h.uid, false)?)?
                == m.target.owner_lock,
            "owner lock identity",
        )?;
        h.audit_admission()?;
        let owner = h.namespace.read("OWNER.json", h.uid, CAP)?;
        let decoded = format::decode_owner(&owner.bytes, &h.caps)?;
        binding(
            owner.sha256 == m.target.owner_sha256
                && decoded.installation_id == m.target.installation_id,
            "owner installation/digest",
        )?;
        ensure!(
            hashed(h.root.regular(PAUSE, h.uid, false)?)? == self.pause,
            "pause changed"
        );
        let path = marker_path(self.coordinate());
        let file = h.root.regular(&path, h.uid, false)?;
        binding(
            Identity::file(&file)? == m.marker_identity,
            "marker inode changed",
        )?;
        let (marker, sha): (Marker, _) = read_json(file, CAP, &m.marker_sha256)?;
        binding(
            marker == m.marker && sha == m.marker_sha256,
            "marker bytes/transaction/schema changed",
        )?;
        binding(
            Identity::dir(&Dir::open_root(&m.case_dir_realpath)?)? == m.case_dir
                && Identity::dir(&self.case)? == m.case_dir,
            "case directory changed",
        )?;
        Ok(())
    }
    fn preserved(&self, path: &str) -> Result<()> {
        binding(
            self.manifest
                .preservation
                .iter()
                .any(|p| p.original_path == path)
                || self.manifest.absent_originals.iter().any(|p| p == path),
            &format!("required original preservation/absence record missing: {path}"),
        )
    }
    fn transaction(&self) -> Result<candle_audit::ReleaseBinding> {
        let b = candle_audit::release_binding(self)?;
        for path in &b.preservation_paths {
            self.preserved(path)?;
        }
        let m = &self.manifest.marker;
        binding(
            b.epoch == m.epoch
                && b.transaction.tx == m.tx_id
                && b.transaction.new_sha == m.expected_sha,
            "approved Bound/epoch/transaction mismatch",
        )?;
        Ok(b)
    }
}
struct Receipt {
    file: File,
    parent: Dir,
    parent_path: PathBuf,
    name: String,
    uid: u32,
    common: Value,
}
impl Receipt {
    fn append(&mut self, stage: &str, details: Value) -> Result<()> {
        fault(stage)?;
        ensure!(
            Identity::dir(&Dir::open_root(&self.parent_path)?)? == Identity::dir(&self.parent)?
                && Identity::file(&self.parent.regular(&self.name, self.uid, false)?)?
                    == Identity::file(&self.file)?
                && self.file.metadata()?.nlink() == 1,
            "receipt identity changed"
        );
        serde_json::to_writer(
            &mut self.file,
            &json!({"stage":stage,"binding":self.common,"details":details}),
        )?;
        self.file.write_all(b"\n")?;
        self.file.sync_all()?;
        self.parent.sync()?;
        Ok(())
    }
}
fn create_new(dir: &Dir, path: &str, uid: u32) -> Result<(File, Dir)> {
    let (parent, name) = dir.parent(path)?;
    let c = CString::new(name)?;
    let fd = unsafe {
        libc::openat(
            parent.0.as_raw_fd(),
            c.as_ptr(),
            libc::O_RDWR
                | libc::O_CREAT
                | libc::O_EXCL
                | libc::O_NOFOLLOW
                | libc::O_CLOEXEC
                | libc::O_APPEND,
            0o600,
        )
    };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(Exit {
                code: 2,
                detail: "receipt/temp already exists".into(),
            }
            .into());
        }
        return Err(e.into());
    }
    let f = unsafe { File::from_raw_fd(fd) };
    let checked = parent.regular(c.to_str()?, uid, false)?;
    ensure!(
        Identity::file(&f)? == Identity::file(&checked)?,
        "new file identity"
    );
    Ok((f, parent))
}
fn validate_manifest(
    args: &Args,
    h: &Arc<StoreHandle>,
) -> Result<(OfflineRelease, authority::Evidence)> {
    let memory = h.transient.reserve(CAP * 8)?;
    let (m, sha): (Manifest, _) = read_json(absolute_file(&args.manifest, h.uid)?, CAP, &args.sha)?;
    binding(sha == args.sha, "manifest SHA mismatch")?;
    binding(
        m.schema == "candle-audit-release" && m.version == 1,
        "unsupported manifest schema/version",
    )?;
    binding(
        m.marker.schema == "candle-audit-quarantine" && m.marker.version == 1,
        "unsupported marker schema/version",
    )?;
    binding(
        m.marker.coordinate == args.coordinate
            && m.approval_scope.coordinate == args.coordinate
            && m.approval_scope.marker == marker_path(&args.coordinate),
        "approval coordinate/marker",
    )?;
    binding(
        m.target.root_realpath == args.root && Identity::dir(&h.root)? == m.target.root,
        "approved data root",
    )?;
    for value in [
        &m.case_id,
        &m.executor,
        &m.approval_ref,
        &m.approved_at,
        &m.target_revision,
        &m.execution_revision,
        &m.preservation_complete.completed_at,
        &m.preservation_complete.executor,
        &m.marker.error_class,
        &m.marker.source_kind,
        &m.marker.observed_at,
        &m.marker.cycle_id,
    ] {
        binding(
            !value.trim().is_empty(),
            "empty required approval/source field",
        )?;
    }
    binding(
        [&m.target_revision, &m.execution_revision].iter().all(|s| {
            matches!(s.len(), 40 | 64)
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        }),
        "revision format",
    )?;
    for at in [
        &m.approved_at,
        &m.preservation_complete.completed_at,
        &m.marker.observed_at,
    ] {
        binding(
            chrono::DateTime::parse_from_rfc3339(at).is_ok(),
            "approval/source timestamp format",
        )?;
    }
    let mut absent = std::collections::BTreeSet::new();
    for path in &m.absent_originals {
        paths::components(path)?;
        binding(
            absent.insert(path) && !m.preservation.iter().any(|p| p.original_path == *path),
            "inconsistent absence evidence",
        )?;
    }
    outside(&m.case_dir_realpath, &m.target.root)?;
    binding(
        !m.case_dir_realpath.starts_with(&args.root),
        "case inside root",
    )?;
    let case = Dir::open_root(&m.case_dir_realpath)?;
    binding(
        Identity::dir(&case)? == m.case_dir,
        "case directory identity",
    )?;
    let manifest_relative = relative(&m.case_dir_realpath, &args.manifest)?;
    binding(
        hashed(case.regular(manifest_relative, h.uid, false)?)?.sha256 == args.sha,
        "case manifest identity/digest",
    )?;
    let receipt_relative = relative(&m.case_dir_realpath, &args.receipt)?;
    let (parent, _) = case.parent(receipt_relative)?;
    outside(
        args.receipt.parent().context("receipt parent")?,
        &m.target.root,
    )?;
    binding(
        Identity::dir(&parent)? == Identity::dir(&Dir::open_root(args.receipt.parent().unwrap())?)?,
        "receipt parent identity",
    )?;
    for record in [
        &m.revision_evidence,
        &m.error_log,
        &m.preservation_complete.record,
    ] {
        binding(
            hashed(case.regular(&record.path, h.uid, false)?)?.sha256 == record.sha256,
            "case record digest",
        )?;
    }
    binding(
        hashed(absolute_file(&std::env::current_exe()?, h.uid)?)?.sha256 == m.tool_sha256,
        "actual executable SHA",
    )?;
    let mut originals = std::collections::BTreeSet::new();
    let mut copies = std::collections::BTreeSet::new();
    let mut marker_preserved = false;
    for entry in &m.preservation {
        paths::components(&entry.original_path)?;
        binding(
            originals.insert(&entry.original_path) && copies.insert(&entry.path),
            "duplicate preservation path",
        )?;
        let actual = hashed(case.regular(&entry.path, h.uid, false)?)?;
        binding(
            actual.sha256 == entry.sha256 && actual.bytes == entry.bytes,
            "preserved bytes/digest",
        )?;
        if entry.original_path == marker_path(&args.coordinate) {
            binding(actual.sha256 == m.marker_sha256, "preserved marker differs")?;
            marker_preserved = actual.sha256 == m.marker_sha256;
        }
    }
    binding(marker_preserved, "original marker preservation missing")?;
    let mut dests = std::collections::BTreeSet::new();
    for entry in &m.restore_files {
        paths::components(&entry.destination)?;
        binding(
            dests.insert(&entry.destination)
                && m.approval_scope.restore_files.contains(&entry.destination),
            "restore destination outside approval",
        )?;
        binding(
            m.preservation.iter().any(|p| {
                p.path == entry.source && p.bytes == entry.bytes && p.sha256 == entry.sha256
            }),
            "restore source not preserved",
        )?;
    }
    binding(
        m.approval_scope.restore_files.len() == dests.len(),
        "approval restore set mismatch",
    )?;
    reader::resolve(h, &args.coordinate)?;
    let pause = hashed(h.root.regular(PAUSE, h.uid, false)?)?;
    let (lease, maintenance) = h.audit_lease()?;
    let cap = OfflineRelease {
        h: h.clone(),
        manifest: m,
        pause,
        case,
        _memory: memory,
        _lease: lease,
        _maintenance: maintenance,
    };
    cap.check_controls()?;
    cap.transaction()?;
    let evidence = authority::Evidence::new(h)?;
    Ok((cap, evidence))
}
fn current_destination(cap: &OfflineRelease, path: &str) -> Result<Option<Hashed>> {
    match cap.h.root.regular(path, cap.h.uid, false) {
        Ok(f) => Ok(Some(hashed(f)?)),
        Err(e) if e.is_not_found() => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn authorize_restore(cap: &OfflineRelease, entry: &RestoreFile) -> Result<()> {
    let b = cap.transaction()?;
    let c = cap.coordinate();
    if entry.destination == c {
        binding(
            entry.sha256 == b.transaction.new_sha,
            "canonical restore SHA is not transaction new_sha",
        )?;
        return Ok(());
    }
    binding(
        entry.affected_coordinates.iter().any(|p| p == c),
        "shared proof/raw impact coordinates missing",
    )?;
    if let Some(id) = entry
        .destination
        .strip_prefix("candle-ingestion/row-proofs/")
        .and_then(|s| s.strip_suffix(".json"))
    {
        binding(
            crate::candle_csv::is_hash(id)
                && b.transaction.proof_ids.iter().any(|p| p == id)
                && entry.sha256 == id,
            "proof restore not authenticated by WAL",
        )?;
        return Ok(());
    }
    let id = entry
        .reference_proof_id
        .as_ref()
        .context("raw restore requires reference proof")?;
    binding(
        b.transaction.proof_ids.contains(id),
        "raw reference proof absent from WAL",
    )?;
    let path = format!("candle-ingestion/row-proofs/{id}.json");
    // Authenticate before deserializing references, using the existing Proof DTO.
    // If damaged, only its separately preserved exact WAL-authenticated bytes qualify.
    let file = match current_destination(cap, &path)? {
        Some(actual) if actual.sha256 == *id => cap.h.root.regular(&path, cap.h.uid, false)?,
        _ => {
            let saved = cap
                .manifest
                .preservation
                .iter()
                .find(|p| p.original_path == path && p.sha256 == *id)
                .context("authenticated preserved reference proof missing")?;
            cap.case.regular(&saved.path, cap.h.uid, false)?
        }
    };
    let (proof, actual): (crate::candle_provenance::Proof, _) = read_json(file, CAP, id)?;
    binding(
        actual == *id && proof.coordinate == c,
        "raw reference proof authentication",
    )?;
    binding(
        proof.provider_proofs.iter().any(|p| {
            p.raw_response_ref == entry.destination
                && p.raw_response_ref
                    == format!("candle-ingestion/provider-raw/{}.json", p.response_hash)
                && p.response_hash == entry.sha256
        }),
        "raw restore is not an authenticated response",
    )?;
    Ok(())
}
fn restore(
    cap: &OfflineRelease,
    path: &str,
    receipt: &mut Receipt,
    changed: &Cell<bool>,
) -> Result<()> {
    let entry = cap
        .manifest
        .restore_files
        .iter()
        .find(|e| e.destination == path)
        .context("restore file outside manifest")?;
    authorize_restore(cap, entry)?;
    let before = current_destination(cap, path)?;
    binding(
        before.as_ref().map(|v| v.sha256.as_str()) == entry.before_sha256.as_deref(),
        "restore preimage mismatch",
    )?;
    let mut source = cap.case.regular(&entry.source, cap.h.uid, false)?;
    let source_stamp = authority::evidence_stamp(&source)?;
    let _memory = cap.h.transient.reserve(128 * 1024)?;
    let (parent, name) = cap.h.root.parent(path)?;
    let parent_id = Identity::dir(&parent)?;
    let temp_name = format!(".{name}.audit-release-{}.tmp", crate::candle_wal::tx_id());
    receipt.append("restore_prepared",json!({"destination":path,"source":entry.source,"temporary":temp_name,"before_sha256":entry.before_sha256,"before_identity":before.as_ref().map(|b|&b.identity)}))?;
    let (mut temp, _) = create_new(&parent, &temp_name, cap.h.uid)?;
    let mode = match before {
        Some(_) => {
            cap.h
                .root
                .regular(path, cap.h.uid, false)?
                .metadata()?
                .permissions()
                .mode()
                & 0o777
        }
        None => 0o600,
    };
    temp.set_permissions(std::fs::Permissions::from_mode(mode))?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buf = [0; 65536];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ensure!(bytes <= entry.bytes, "restore source grew");
        hash.update(&buf[..n]);
        temp.write_all(&buf[..n])?;
    }
    binding(
        bytes == entry.bytes
            && hex::encode(hash.finalize()) == entry.sha256
            && source_stamp == authority::evidence_stamp(&source)?,
        "restore source bytes/digest",
    )?;
    ensure!(
        temp.metadata()?.len() == bytes
            && temp.metadata()?.nlink() == 1
            && temp.metadata()?.uid() == cap.h.uid
            && temp.metadata()?.permissions().mode() & 0o777 == mode,
        "temporary ownership/length/mode"
    );
    temp.sync_all()?;
    cap.check_controls()?;
    cap.transaction()?;
    binding(
        current_destination(cap, path)? == before,
        "restore destination changed",
    )?;
    binding(
        Identity::dir(&cap.h.root.parent(path)?.0)? == parent_id,
        "restore parent changed",
    )?;
    binding(
        Identity::file(&parent.regular(&temp_name, cap.h.uid, false)?)? == Identity::file(&temp)?,
        "restore temporary inode changed",
    )?;
    let src = CString::new(temp_name)?;
    let dst = CString::new(name)?;
    changed.set(true);
    let rc = unsafe {
        libc::renameat(
            parent.0.as_raw_fd(),
            src.as_ptr(),
            parent.0.as_raw_fd(),
            dst.as_ptr(),
        )
    };
    ensure!(
        rc == 0,
        "restore rename: {}",
        std::io::Error::last_os_error()
    );
    fault("restore_parent_sync")?;
    parent.sync()?;
    cap.check_controls()?;
    let after = current_destination(cap, path)?.context("restore destination absent")?;
    binding(
        after.sha256 == entry.sha256 && after.bytes == entry.bytes,
        "restore result digest",
    )?;
    receipt.append("restored",json!({"destination":path,"before_sha256":entry.before_sha256,"before_identity":before.map(|b|b.identity),"after_identity":after.identity,"actual_sha256":after.sha256,"bytes":after.bytes,"rename":true,"parent_sync":true,"marker_retained":true}))?;
    Ok(())
}
fn execute(args: &Args, changed: &Cell<bool>) -> Result<()> {
    // No output is created before the real OS flock succeeds.
    let h = StoreHandle::open_existing_owner(
        &args.root,
        &Caps::default(),
        Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )
    .map_err(|e| {
        if e.kind == ErrorKind::OwnerBusy {
            anyhow::Error::new(Exit {
                code: 10,
                detail: e.to_string(),
            })
        } else {
            e.into()
        }
    })?;
    let (cap, evidence) = validate_manifest(args, &h)?;
    let output = relative(&cap.manifest.case_dir_realpath, &args.receipt)?;
    let (file, parent) = create_new(&cap.case, output, h.uid)?;
    let mut receipt = Receipt {
        file,
        parent,
        parent_path: args.receipt.parent().unwrap().to_path_buf(),
        name: args
            .receipt
            .file_name()
            .unwrap()
            .to_str()
            .context("receipt UTF8")?
            .into(),
        uid: h.uid,
        common: json!({"manifest_sha256":args.sha,"case_id":cap.manifest.case_id,"execution_id":crate::candle_wal::tx_id(),"tool_sha256":cap.manifest.tool_sha256,"mode":args.mode.name(),"target":cap.manifest.target,"approval_ref":cap.manifest.approval_ref,"approved_marker":cap.manifest.marker,"marker_identity":cap.manifest.marker_identity,"marker_sha256":cap.manifest.marker_sha256}),
    };
    receipt.append("started", json!({"verification_complete":false}))?;
    let operation = (|| -> Result<()> {
        if args.mode == Mode::Restore {
            restore(
                &cap,
                args.restore.as_deref().unwrap(),
                &mut receipt,
                changed,
            )?;
            return receipt.append("final",json!({"exit":0,"marker_retained":true,"verification_complete":false,"resolved":false}));
        }
        let evidence = RefCell::new(evidence);
        let report = candle_audit::inspect_release(&cap, &evidence);
        cap.check_controls()?;
        let n = report.rows_verified.unwrap_or(0);
        if report.outcome != candle_audit::Outcome::Verified
            || n == 0
            || report.canonical_sha256.is_none()
        {
            receipt.append("verification_failed", json!({"verification_complete":false,"rows_verified":report.rows_verified,
                "actual_canonical_sha256":report.canonical_sha256,"partial_files":evidence.borrow().files,
                "outcome":format!("{:?}",report.outcome),"detail":report.detail}))?;
        }
        ensure!(
            report.outcome == candle_audit::Outcome::Verified
                && n > 0
                && report.canonical_sha256.is_some(),
            "full verification incomplete/zero rows: {:?}: {:?}",
            report.outcome,
            report.detail
        );
        binding(
            report.epoch.as_ref() == Some(&cap.manifest.marker.epoch)
                && report.tx.as_ref() == Some(&cap.manifest.marker.tx_id)
                && report.new_sha.as_ref() == Some(&cap.manifest.marker.expected_sha),
            "full transaction binding",
        )?;
        let actual = evidence.borrow();
        actual.stable()?;
        for file in &actual.files {
            cap.preserved(&file.path)?;
        }
        let proof_count = actual.files.iter().filter(|f| f.kind == "proof").count();
        let raw_count = actual.files.iter().filter(|f| f.kind == "raw").count();
        let details = json!({"verification_complete":true,"rows_verified":n,"actual_canonical_sha256":report.canonical_sha256,"expected_canonical_sha256":cap.manifest.marker.expected_sha,"files":actual.files,"proof_count":proof_count,"raw_count":raw_count,"marker_preserved":true});
        receipt.append(
            if args.mode == Mode::Apply {
                "verified_before_unlink"
            } else {
                "verified_dry_run"
            },
            details,
        )?;
        release_hook();
        cap.check_controls()?;
        cap.transaction()?;
        actual.stable()?;
        if args.mode == Mode::Apply {
            let path = marker_path(cap.coordinate());
            let (parent, name) = h.root.parent(&path)?;
            let parent_id = Identity::dir(&parent)?;
            cap.check_controls()?;
            binding(
                Identity::dir(&h.root.parent(&path)?.0)? == parent_id,
                "marker parent changed",
            )?;
            let name = CString::new(name)?;
            changed.set(true);
            let rc = unsafe { libc::unlinkat(parent.0.as_raw_fd(), name.as_ptr(), 0) };
            ensure!(
                rc == 0,
                "marker unlink: {}",
                std::io::Error::last_os_error()
            );
            receipt.append("unlinked", json!({"unlink":true,"parent_sync":false}))?;
            fault("delete_parent_sync")?;
            parent.sync()?;
            ensure!(
                hashed(h.root.regular(PAUSE, h.uid, false)?)? == cap.pause,
                "pause changed after unlink"
            );
            h.audit_admission()?;
            ensure!(!h.root.exists(&path)?, "marker still present after unlink");
            receipt.append("parent_synced", json!({"unlink":true,"parent_sync":true}))?;
        }
        receipt.append("final",json!({"exit":0,"marker_retained":args.mode==Mode::Dry,"verification_complete":true,"resolved":false}))?;
        Ok(())
    })();
    if let Err(error) = &operation {
        let code = if changed.get() {
            13
        } else {
            error.downcast_ref::<Exit>().map_or(11, |e| e.code)
        };
        let _=receipt.append("failed",json!({"exit":code,"verification_complete":false,"root_mutation_started":changed.get(),"resolved":false,"detail":format!("{error:#}")}));
    }
    operation
}
pub(crate) fn run(raw: impl IntoIterator<Item = String>) -> i32 {
    let args = match parse(raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("audit-release: {e:#}");
            return 2;
        }
    };
    let changed = Cell::new(false);
    match execute(&args, &changed) {
        Ok(()) => {
            println!(
                "{}",
                json!({"status":"ok","mode":args.mode.name(),"resolved":false})
            );
            0
        }
        Err(e) => {
            let code = if changed.get() {
                13
            } else {
                e.downcast_ref::<Exit>().map_or(11, |e| e.code)
            };
            eprintln!(
                "audit-release exit={code} unresolved=true mutation_started={}: {e:#}",
                changed.get()
            );
            code
        }
    }
}
#[cfg(test)]
thread_local! {
    pub(crate) static FAULT: RefCell<Option<String>> = const {RefCell::new(None)};
    pub(crate) static BEFORE_UNLINK: RefCell<Option<Box<dyn FnOnce()>>> = const {RefCell::new(None)};
}
fn fault(stage: &str) -> Result<()> {
    #[cfg(test)]
    if FAULT.with(|f| f.borrow().as_deref() == Some(stage)) {
        anyhow::bail!("injected release {stage}")
    }
    #[cfg(not(test))]
    let _ = stage;
    Ok(())
}
fn release_hook() {
    #[cfg(test)]
    BEFORE_UNLINK.with(|f| {
        if let Some(f) = f.borrow_mut().take() {
            f()
        }
    });
}
