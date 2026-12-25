//! BT-BOOT-FAST bounded evidence. Hash the bytes fed to the existing codecs.
//! A file source retains its open inode across replay; no path-based second read
//! may borrow the hash of a previous read. No durable cache or scratch files.
use crate::{
    boot_recovery_metrics::{self as metrics, Source},
    candle_csv::{sha, Row},
    series_ledger_store::{ErrorKind, StoreError, StoreHandle},
};
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

pub(crate) mod projection;

pub(crate) const WORKSPACE: usize = 8 * 1024 * 1024;
pub(crate) const BLOCK: usize = 114_688;
// Initial capacity is not an input-length limit. Unusually large individual
// values retain extra, pre-allocation charges in the existing shared budget.
const INITIAL_LINE: usize = 8 * 1024;
pub(crate) fn capacity(detail: &str) -> anyhow::Error {
    StoreError::new(ErrorKind::CapacityExceeded, detail).into()
}
pub(crate) fn budget(
    root: &str,
) -> Result<Option<std::sync::Arc<crate::series_ledger_store::owner::Budget>>> {
    if let Some(budget) = crate::candle_audit::budget(root) {
        return Ok(Some(budget));
    }
    if !Path::new(root).is_absolute() {
        return Ok(None);
    }
    match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => Ok(Some(owner.transient.clone())),
        Err(error)
            if error.kind == ErrorKind::OwnerMismatch
                && error.detail == "root is not registered" =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}
pub(crate) fn reserve(root: &str) -> Result<Option<crate::series_ledger_store::owner::Ticket>> {
    budget(root)?
        .map(|b| b.reserve(WORKSPACE))
        .transpose()
        .map_err(Into::into)
}
/// Serde retains its largest scratch buffer. Keep a high-water reservation for
/// the whole decoder, even when accounting restarts for the next element.
pub(crate) struct ScalarMemory {
    budget: Option<std::sync::Arc<crate::series_ledger_store::owner::Budget>>,
    ticket: std::cell::RefCell<Option<crate::series_ledger_store::owner::Ticket>>,
    current: std::cell::Cell<usize>,
    covered: std::cell::Cell<usize>,
    pub error: std::cell::RefCell<Option<anyhow::Error>>,
}
impl ScalarMemory {
    pub fn new(budget: Option<std::sync::Arc<crate::series_ledger_store::owner::Budget>>) -> Self {
        Self {
            budget,
            ticket: std::cell::RefCell::new(None),
            current: std::cell::Cell::new(0),
            covered: std::cell::Cell::new(512 * 1024),
            error: std::cell::RefCell::new(None),
        }
    }
    pub fn reset(&self) {
        self.current.set(0);
    }
    pub fn ensure(&self, bytes: usize) -> Result<()> {
        if bytes <= self.covered.get() {
            return Ok(());
        }
        let extra = bytes
            .checked_sub(self.covered.get())
            .and_then(|n| n.checked_add(65535))
            .map(|n| n / 65536 * 65536)
            .ok_or_else(|| capacity("scalar accounting overflow"))?;
        let mut ticket = self.ticket.borrow_mut();
        if let Some(ticket) = ticket.as_mut() {
            ticket.grow(extra)?;
        } else if let Some(budget) = &self.budget {
            *ticket = Some(budget.reserve(extra)?);
        } else if bytes > 128 * 1024 * 1024 - WORKSPACE {
            return Err(capacity("standalone scalar workspace"));
        }
        self.covered.set(self.covered.get() + extra);
        Ok(())
    }
    pub fn consume(&self, bytes: &[u8], json: bool) -> Result<()> {
        // Same conservative quote/container accounting as reserve_json_authority,
        // but only one scalar/ProviderProof is live. CSV shape is checked before
        // Row::parse so malformed comma-heavy input cannot allocate a huge split vector.
        let mut amount = bytes
            .len()
            .checked_mul(8)
            .ok_or_else(|| capacity("scalar accounting overflow"))?;
        if json {
            let unit = 4
                * (std::mem::size_of::<crate::candle_provenance::Proof>()
                    + std::mem::size_of::<crate::candle_ingestion::ProviderProof>()
                    + 4 * std::mem::size_of::<String>());
            for byte in bytes {
                let n = match byte {
                    b'"' => 4 * std::mem::size_of::<String>(),
                    b'[' | b'{' => unit,
                    _ => 0,
                };
                amount = amount
                    .checked_add(n)
                    .ok_or_else(|| capacity("scalar accounting overflow"))?;
            }
        }
        let next = self
            .current
            .get()
            .checked_add(amount)
            .ok_or_else(|| capacity("scalar accounting overflow"))?;
        self.ensure(next)?;
        self.current.set(next);
        Ok(())
    }
}
pub(crate) fn open(path: &Path) -> Result<File> {
    File::open(path).map_err(Into::into)
}
/// Legacy callers classify missing evidence as a coordinate conflict. Keep the
/// original io::Error, while physical readers may still supply StoreError.
pub(crate) fn is_not_found(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            || cause
                .downcast_ref::<StoreError>()
                .is_some_and(StoreError::is_not_found)
    })
}
pub(crate) struct HashRead<R> {
    reader: crate::util::HashingReader<R>,
    source: Source,
}
impl<R> HashRead<R> {
    pub fn new(inner: R, source: Source) -> Self {
        Self {
            reader: crate::util::HashingReader::new(inner),
            source,
        }
    }
    pub fn digest(&self) -> String {
        self.reader.digest_hex()
    }
    pub fn inner(&self) -> &R {
        &self.reader.inner
    }
    pub fn into_inner(self) -> R {
        self.reader.inner
    }
    pub fn bytes_read(&self) -> u64 {
        self.reader.bytes_read()
    }
}
impl<R: Read> Read for HashRead<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = crate::candle_audit::read(&mut self.reader.inner, b, self.source)?;
        self.reader.record(&b[..n])?;
        metrics::add(self.source, n);
        metrics::progress(false, "evidence_read");
        Ok(n)
    }
}
pub(crate) fn hash_file(path: &Path, source: Source) -> Result<String> {
    let mut input = HashRead::new(open(path)?, source);
    let mut b = [0; 64 * 1024];
    while input.read(&mut b)? != 0 {}
    Ok(input.digest())
}

pub(crate) enum Rows<'a> {
    Slice(&'a [Row]),
    File {
        file: File,
        expected: String,
        actual_sha: Option<String>,
        budget: Option<std::sync::Arc<crate::series_ledger_store::owner::Budget>>,
    },
}
impl<'a> Rows<'a> {
    pub fn open(root: &str, path: &Path, expected: &str) -> Result<Self> {
        Ok(Self::File {
            file: open(path)?,
            expected: expected.into(),
            actual_sha: None,
            budget: budget(root)?,
        })
    }
    pub(crate) fn from_file(root: &str, file: File, expected: &str) -> Result<Self> {
        Ok(Self::File {
            file,
            expected: expected.into(),
            actual_sha: None,
            budget: budget(root)?,
        })
    }
    pub fn actual_sha(&self) -> Option<&str> {
        match self {
            Self::File { actual_sha, .. } => actual_sha.as_deref(),
            Self::Slice(_) => None,
        }
    }
    pub fn visit(&mut self, mut f: impl FnMut(&Row, usize) -> Result<()>) -> Result<usize> {
        match self {
            Self::Slice(rows) => {
                for (i, row) in rows.iter().enumerate() {
                    f(row, i)?;
                }
                Ok(rows.len())
            }
            Self::File {
                file,
                expected,
                actual_sha,
                budget,
            } => {
                *actual_sha = None;
                file.seek(SeekFrom::Start(0))?;
                let mut reader =
                    BufReader::with_capacity(64 * 1024, HashRead::new(file, Source::Csv));
                let memory = ScalarMemory::new(budget.clone());
                let mut line = Vec::with_capacity(INITIAL_LINE);
                let mut count = 0;
                loop {
                    line.clear();
                    memory.reset();
                    loop {
                        let available = reader.fill_buf()?;
                        if available.is_empty() {
                            break;
                        }
                        let n = available
                            .iter()
                            .position(|v| *v == b'\n')
                            .map_or(available.len(), |i| i + 1);
                        memory.consume(&available[..n], false)?;
                        line.extend_from_slice(&available[..n]);
                        reader.consume(n);
                        if line.last() == Some(&b'\n') {
                            break;
                        }
                    }
                    if line.is_empty() {
                        break;
                    }
                    if line.last() == Some(&b'\n') {
                        line.pop();
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                    }
                    let text = std::str::from_utf8(&line)?;
                    let commas = line.iter().filter(|b| **b == b',').count();
                    ensure!(matches!(commas, 5 | 9), "invalid candle CSV shape");
                    let row = Row::parse(text)?;
                    f(&row, count)?;
                    count += 1;
                }
                ensure!(
                    reader.get_ref().digest() == *expected,
                    "canonical CSV hash mismatch"
                );
                *actual_sha = Some(reader.get_ref().digest());
                Ok(count)
            }
        }
    }
}

#[repr(C)]
pub(crate) struct Slot {
    pub hash: [u8; 32],
    pub ordinal: u64,
    pub group: u32,
    pub found: u32,
}
const _: () = assert!(std::mem::size_of::<Slot>() == 48);
struct Group {
    id: String,
    source: String,
    basis: String,
}
pub(crate) fn verify(
    root: &str,
    coordinate: &str,
    rows: &mut Rows<'_>,
    expected_ids: Option<&[String]>,
) -> Result<usize> {
    verify_checked(root, coordinate, rows, expected_ids, |_, _| Ok(()))
}
pub(crate) fn verify_checked(
    root: &str,
    coordinate: &str,
    rows: &mut Rows<'_>,
    expected_ids: Option<&[String]>,
    mut check: impl FnMut(&Row, usize) -> Result<()>,
) -> Result<usize> {
    verify_observed(root, coordinate, rows, expected_ids, &mut check, None)
}
pub(crate) fn verify_observed(
    root: &str,
    coordinate: &str,
    rows: &mut Rows<'_>,
    expected_ids: Option<&[String]>,
    check: impl FnMut(&Row, usize) -> Result<()>,
    evidence: Option<&std::cell::RefCell<Evidence>>,
) -> Result<usize> {
    verify_observed_inner(root, coordinate, rows, expected_ids, check, evidence, false)
}

/// Normal received-row use permits absent proof/raw files, while every
/// existing proof and every CSV row still receives its integrity checks.
pub(crate) fn verify_received(
    root: &str, coordinate: &str, rows: &mut Rows<'_>, expected_ids: Option<&[String]>,
) -> Result<usize> {
    verify_received_checked(root, coordinate, rows, expected_ids, |_, _| Ok(()))
}
pub(crate) fn verify_received_checked(
    root: &str, coordinate: &str, rows: &mut Rows<'_>, expected_ids: Option<&[String]>,
    check: impl FnMut(&Row, usize) -> Result<()>,
) -> Result<usize> {
    verify_observed_inner(root, coordinate, rows, expected_ids, check, None, true)
}
fn verify_observed_inner(
    root: &str, coordinate: &str, rows: &mut Rows<'_>, expected_ids: Option<&[String]>,
    mut check: impl FnMut(&Row, usize) -> Result<()>,
    evidence: Option<&std::cell::RefCell<Evidence>>, allow_missing: bool,
) -> Result<usize> {
    let _measurement = crate::boot_recovery_metrics::Validation::start();
    let _ticket = reserve(root)?;
    #[cfg(test)]
    VERIFY_BARRIER.with(|b| {
        if let Some(b) = b.borrow_mut().take() {
            b.wait();
            b.wait();
        }
    });
    let representatives = ScalarMemory::new(budget(root)?);
    let mut slots = Vec::with_capacity(BLOCK);
    let mut groups: Vec<Group> = Vec::new();
    let mut group_bytes = 0;
    if expected_ids.is_some_and(|ids| ids.len() > 512 * 1024) {
        return Err(capacity("WAL proof index workspace"));
    }
    let mut visited = expected_ids.map(|ids| vec![false; ids.len()]);
    let n = rows.visit(|row, ordinal| {
        crate::candle_audit::pace()?;
        check(row, ordinal)?;
        if row.source == "legacy_unattributed" {
            ensure!(row.proof_id.is_empty(), "legacy row cannot claim proof");
            return Ok(());
        }
        if let (Some(ids), Some(visited)) = (expected_ids, visited.as_mut()) {
            let mut found = false;
            for (i, id) in ids.iter().enumerate() {
                if id == &row.proof_id {
                    visited[i] = true;
                    found = true;
                }
            }
            ensure!(found, "CSV proof absent from WAL");
        }
        let bytes = row.proof_id.len() + row.source.len() + row.price_basis.len() + 128;
        if slots.len() == BLOCK || group_bytes + bytes > 512 * 1024 {
            check_block(root, coordinate, &mut slots, &groups, evidence, allow_missing)?;
            slots.clear();
            groups.clear();
            group_bytes = 0;
        }

        let index = if let Some(i) = groups.iter().position(|g| g.id == row.proof_id) {
            ensure!(
                groups[i].source == row.source && groups[i].basis == row.price_basis,
                "proof source/basis mismatch"
            );
            i
        } else {
            group_bytes += bytes;
            representatives.ensure(
                group_bytes
                    .checked_mul(2)
                    .ok_or_else(|| capacity("representative accounting overflow"))?,
            )?;
            groups.push(Group {
                id: row.proof_id.clone(),
                source: row.source.clone(),
                basis: row.price_basis.clone(),
            });
            groups.len() - 1
        };
        let content = row.content_hash();
        ensure!(
            row.row_hash == sha(format!("{content}{}", row.proof_id).as_bytes()),
            "row_hash mismatch"
        );
        let mut hash = [0; 32];
        hex::decode_to_slice(&content, &mut hash)?;
        slots.push(Slot {
            hash,
            ordinal: ordinal as u64,
            group: index as u32,
            found: 0,
        });
        Ok(())
    })?;
    check_block(root, coordinate, &mut slots, &groups, evidence, allow_missing)?;
    ensure!(
        visited.as_ref().is_none_or(|v| v.iter().all(|v| *v)),
        "WAL proof absent from CSV"
    );
    Ok(n)
}
fn check_block(
    root: &str,
    coordinate: &str,
    slots: &mut [Slot],
    groups: &[Group],
    evidence: Option<&std::cell::RefCell<Evidence>>,
    allow_missing: bool,
) -> Result<()> {
    slots.sort_unstable_by_key(|slot| (slot.group, slot.hash));
    for (index, group) in groups.iter().enumerate() {
        let start = slots.partition_point(|s| s.group < index as u32);
        let end = slots.partition_point(|s| s.group <= index as u32);
        crate::candle_provenance::stream::verify_proof(
            root,
            coordinate,
            &group.id,
            &group.source,
            &group.basis,
            &mut slots[start..end],
            evidence,
            allow_missing,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_fast_streaming_csv_uses_open_inode_and_rejects_late_hash_failure() {
        let root_dir = crate::test_temp::TestTempDir::new("boot-csv");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("input.csv");
        let first = Row::legacy(crate::candle::Candle::new(100, 1., 2., 1., 2., 1.)).encode();
        let second = Row::legacy(crate::candle::Candle::new(200, 1., 2., 1., 2., 1.)).encode();
        std::fs::write(&path, &first).unwrap();
        let mut source = Rows::open(root.to_str().unwrap(), &path, &sha(first.as_bytes())).unwrap();
        let replacement = root.join("new.csv");
        std::fs::write(&replacement, &second).unwrap();
        std::fs::rename(replacement, &path).unwrap();
        assert_eq!(
            source
                .visit(|row, _| {
                    assert_eq!(row.candle.ts, 100);
                    Ok(())
                })
                .unwrap(),
            1
        );
        let mut wrong = Rows::open(root.to_str().unwrap(), &path, &sha(first.as_bytes())).unwrap();
        assert!(wrong
            .visit(|_, _| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("hash mismatch"));
        let crlf = first.replace('\n', "\r\n");
        std::fs::write(&path, &crlf).unwrap();
        let mut source = Rows::open(root.to_str().unwrap(), &path, &sha(crlf.as_bytes())).unwrap();
        assert_eq!(source.visit(|_, _| Ok(())).unwrap(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
thread_local! { pub(crate) static VERIFY_BARRIER: std::cell::RefCell<Option<std::sync::Arc<std::sync::Barrier>>> = const { std::cell::RefCell::new(None) }; }

#[cfg(test)]
mod scalar_tests {
    use super::*;
    #[test]
    fn boot_fast_streaming_large_scalar_retains_existing_codec_without_length_cap() {
        let root_dir = crate::test_temp::TestTempDir::new("boot-scalar");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let owner = crate::series_ledger_store::test_owner(&root);
        let root_s = root.to_str().unwrap();
        let c = "candle-store/us/1m/LONG.csv";
        let mut row = Row::legacy(crate::candle::Candle::new(100, 1., 2., 1., 2., 1.));
        row.source = "ls".into();
        row.price_basis = "x".repeat(16 * 1024);
        let proof = crate::candle_provenance::Proof {
            schema_version: 2,
            coordinate: c.into(),
            source: row.source.clone(),
            price_basis: row.price_basis.clone(),
            provider_proofs: vec![],
            row_content_hashes: vec![row.content_hash()],
            krx_finality: None,
            migrated_from_proof_id: None,
            migration_plan_sha256: None,
        };
        let encoded = serde_json::to_vec(&proof).unwrap();
        row.proof_id = sha(&encoded);
        row.seal();
        let proof_path = crate::candle_provenance::path(root_s, &row.proof_id);
        std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
        std::fs::write(proof_path, encoded).unwrap();
        crate::candle_provenance::baseline_verify_impl(root_s, c, &[row.clone()], None).unwrap();
        let path = root.join("large.csv");
        let csv = row.encode();
        std::fs::write(&path, &csv).unwrap();
        let mut source = Rows::open(root_s, &path, &sha(csv.as_bytes())).unwrap();
        assert_eq!(verify(root_s, c, &mut source, None).unwrap(), 1);
        assert_eq!(owner.memory_usage().1, 0);
        assert!(owner.transient.peak() <= 128 * 1024 * 1024);
        drop(source);
        drop(owner);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Release-only observations: charges retained paths/FDs before storing them.
/// The same opened bytes feed the existing decoder/hash; path reopens only
/// confirm identity at the end, never supply a borrowed digest.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct MeasuredFile {
    pub kind: String,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}
struct EvidenceFd {
    file: File,
    stamp: EvidenceStamp,
}
pub(crate) struct Evidence {
    dir: crate::series_ledger_store::paths::Dir,
    uid: u32,
    memory: crate::series_ledger_store::owner::Ticket,
    pub files: Vec<MeasuredFile>,
    fds: Vec<EvidenceFd>,
}
pub(crate) type EvidenceStamp = (u64, u64, u64, i64, i64, i64, i64);
pub(crate) fn evidence_stamp(file: &File) -> Result<EvidenceStamp> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    Ok((
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    ))
}
/// No-follow path stamp for the fail-closed proof cache. Only a regular file
/// (never a symlink) yields a stamp; missing/non-regular is `Ok(None)`.
pub(crate) fn path_evidence_stamp(path: &Path) -> std::io::Result<Option<EvidenceStamp>> {
    use std::os::unix::fs::MetadataExt;
    let m = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !m.file_type().is_file() {
        return Ok(None);
    }
    Ok(Some((
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )))
}
impl Evidence {
    pub fn new(h: &StoreHandle) -> Result<Self> {
        Ok(Self {
            dir: h.root.clone(),
            uid: h.uid,
            memory: h.transient.reserve(256)?,
            files: vec![],
            fds: vec![],
        })
    }
    pub fn open(&self, path: &str) -> Result<File> {
        Ok(self.dir.regular(path, self.uid, false)?)
    }
    pub fn record(
        &mut self,
        measured: MeasuredFile,
        file: File,
        before: EvidenceStamp,
    ) -> Result<()> {
        let after = evidence_stamp(&file)?;
        ensure!(
            before == after && measured.bytes == after.2,
            "release evidence changed while read"
        );
        if let Some(i) = self.files.iter().position(|f| f.path == measured.path) {
            ensure!(
                self.files[i].sha256 == measured.sha256
                    && self.files[i].bytes == measured.bytes
                    && self.fds[i].stamp == after,
                "release evidence changed between blocks"
            );
            return Ok(());
        }
        self.memory.grow(
            measured
                .path
                .len()
                .checked_mul(8)
                .and_then(|n| n.checked_add(4096))
                .ok_or_else(|| capacity("release evidence memory"))?,
        )?;
        self.files.push(measured);
        self.fds.push(EvidenceFd { file, stamp: after });
        Ok(())
    }
    pub fn stable(&self) -> Result<()> {
        for (measured, fd) in self.files.iter().zip(&self.fds) {
            ensure!(
                evidence_stamp(&fd.file)? == fd.stamp
                    && evidence_stamp(&self.open(&measured.path)?)? == fd.stamp,
                "release evidence identity changed"
            );
        }
        Ok(())
    }
}
pub(crate) fn observed_open(
    root: &str,
    path: &str,
    evidence: Option<&std::cell::RefCell<Evidence>>,
) -> Result<File> {
    match evidence {
        Some(e) => e.borrow().open(path),
        None => open(&Path::new(root).join(path)),
    }
}
/// Hash one raw/proof path and return its no-follow lstat stamp only when the
/// regular path identity stayed equal to the opened inode across the read.
pub(crate) fn hash_observed_stamped(
    root: &str,
    path: &str,
    source: Source,
) -> Result<(String, Option<EvidenceStamp>)> {
    let full = Path::new(root).join(path);
    let file = open(&full)?;
    let opened = evidence_stamp(&file)?;
    let before = path_evidence_stamp(&full).ok().flatten().filter(|stamp| *stamp == opened);
    let mut input = HashRead::new(file, source);
    let mut b = [0; 64 * 1024];
    while input.read(&mut b)? != 0 {}
    let digest = input.digest();
    let after_fd = evidence_stamp(input.inner())?;
    let after_path = path_evidence_stamp(&full).ok().flatten();
    let stable = before.is_some() && after_fd == opened && after_path == Some(opened);
    Ok((digest, stable.then_some(opened)))
}
pub(crate) fn hash_observed(
    root: &str,
    path: &str,
    source: Source,
    evidence: Option<&std::cell::RefCell<Evidence>>,
) -> Result<String> {
    if let Some(e) = evidence {
        let file = e.borrow().open(path)?;
        let before = evidence_stamp(&file)?;
        let mut input = HashRead::new(file, source);
        let mut b = [0; 64 * 1024];
        while input.read(&mut b)? != 0 {}
        let digest = input.digest();
        let bytes = input.bytes_read();
        let file = input.into_inner();
        e.borrow_mut().record(
            MeasuredFile {
                kind: "raw".into(),
                path: path.into(),
                sha256: digest.clone(),
                bytes,
            },
            file,
            before,
        )?;
        Ok(digest)
    } else {
        hash_file(&Path::new(root).join(path), source)
    }
}
