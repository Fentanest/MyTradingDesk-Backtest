//! BT-BOOT-FAST bounded evidence. Hash the bytes fed to the existing codecs.
//! A file source retains its open inode across replay; no path-based second read
//! may borrow the hash of a previous read. No durable cache or scratch files.
use crate::{candle_csv::{Row, sha}, boot_recovery_metrics::{self as metrics, Source}, series_ledger_store::{StoreHandle, StoreError, ErrorKind}};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, BufRead, BufReader, Seek, SeekFrom}, path::Path};

pub(crate) const WORKSPACE: usize = 8 * 1024 * 1024;
pub(crate) const BLOCK: usize = 114_688;
// Within the reserved scalar workspace, bound the wire input before serde/Row
// allocation. This is capacity failure, never evidence validity or a new format.
pub(crate) const ITEM_WIRE: usize = 8 * 1024;
pub(crate) fn capacity(detail: &str) -> anyhow::Error { StoreError::new(ErrorKind::CapacityExceeded, detail).into() }
pub(crate) fn reserve(root: &str) -> Result<Option<crate::series_ledger_store::owner::Ticket>> {
    match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => Ok(Some(owner.transient.reserve(WORKSPACE)?)),
        // Legacy standalone provenance consumers have no physical owner. They
        // still use the same bounded allocations, but cannot invent a new owner.
        Err(error) if error.kind == ErrorKind::OwnerMismatch && error.detail == "root is not registered" => Ok(None),
        Err(error) => Err(error.into()),
    }
}
pub(crate) fn open(path: &Path) -> Result<File> {
    File::open(path).map_err(|e| StoreError::storage("evidence open", e).into())
}
pub(crate) struct HashRead<R> { pub inner: R, hash: Sha256, source: Source }
impl<R> HashRead<R> {
    pub fn new(inner: R, source: Source) -> Self { Self { inner, hash: Sha256::new(), source } }
    pub fn digest(&self) -> String { hex::encode(self.hash.clone().finalize()) }
}
impl<R: Read> Read for HashRead<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(b)?;
        self.hash.update(&b[..n]); metrics::add(self.source, n); metrics::progress(false, "evidence_read"); Ok(n)
    }
}
pub(crate) fn hash_file(path: &Path, source: Source) -> Result<String> {
    let mut input = HashRead::new(open(path)?, source); let mut b = [0; 64 * 1024];
    while input.read(&mut b)? != 0 {} Ok(input.digest())
}

pub(crate) enum Rows<'a> {
    Slice(&'a [Row]),
    File { file: File, expected: String },
}
impl<'a> Rows<'a> {
    pub fn open(path: &Path, expected: &str) -> Result<Self> { Ok(Self::File { file: open(path)?, expected: expected.into() }) }
    pub fn visit(&mut self, mut f: impl FnMut(&Row, usize) -> Result<()>) -> Result<usize> {
        match self {
            Self::Slice(rows) => { for (i, row) in rows.iter().enumerate() { f(row, i)?; } Ok(rows.len()) }
            Self::File { file, expected } => {
                file.seek(SeekFrom::Start(0))?;
                let mut reader = BufReader::with_capacity(64 * 1024, HashRead::new(file, Source::Csv));
                let mut line = Vec::with_capacity(ITEM_WIRE); let mut count = 0;
                loop {
                    line.clear();
                    loop {
                        let available = reader.fill_buf()?; if available.is_empty() { break; }
                        let n = available.iter().position(|v| *v == b'\n').map_or(available.len(), |i| i + 1);
                        if line.len() + n > ITEM_WIRE { return Err(capacity("CSV scalar workspace")); }
                        line.extend_from_slice(&available[..n]); reader.consume(n);
                        if line.last() == Some(&b'\n') { break; }
                    }
                    if line.is_empty() { break; }
                    if line.last() == Some(&b'\n') { line.pop(); if line.last() == Some(&b'\r') { line.pop(); } }
                    let row = Row::parse(std::str::from_utf8(&line)?)?;
                    f(&row, count)?; count += 1;
                }
                ensure!(reader.get_ref().digest() == *expected, "canonical CSV hash mismatch");
                Ok(count)
            }
        }
    }
}

#[repr(C)]
pub(crate) struct Slot { pub hash: [u8;32], pub ordinal: u64, pub group: u32, pub found: u32 }
const _: () = assert!(std::mem::size_of::<Slot>() == 48);
struct Group { id: String, source: String, basis: String }
pub(crate) fn verify(root: &str, coordinate: &str, rows: &mut Rows<'_>, expected_ids: Option<&[String]>) -> Result<usize> {
    verify_checked(root, coordinate, rows, expected_ids, |_, _| Ok(()))
}
pub(crate) fn verify_checked(root: &str, coordinate: &str, rows: &mut Rows<'_>, expected_ids: Option<&[String]>, mut check: impl FnMut(&Row, usize) -> Result<()>) -> Result<usize> {
    let _ticket = reserve(root)?;
    let mut slots = Vec::with_capacity(BLOCK);
    let mut groups: Vec<Group> = Vec::new(); let mut group_bytes = 0;
    if expected_ids.is_some_and(|ids| ids.len() > 512 * 1024) { return Err(capacity("WAL proof index workspace")); }
    let mut visited = expected_ids.map(|ids| vec![false; ids.len()]);
    let n = rows.visit(|row, ordinal| {
        check(row, ordinal)?;
        if row.source == "legacy_unattributed" { ensure!(row.proof_id.is_empty(), "legacy row cannot claim proof"); return Ok(()); }
        if let (Some(ids), Some(visited)) = (expected_ids, visited.as_mut()) {
            let mut found = false;
            for (i, id) in ids.iter().enumerate() { if id == &row.proof_id { visited[i] = true; found = true; } }
            ensure!(found, "CSV proof absent from WAL");
        }
        let bytes = row.proof_id.len() + row.source.len() + row.price_basis.len() + 128;
        if slots.len() == BLOCK || group_bytes + bytes > 512 * 1024 {
            check_block(root, coordinate, &mut slots, &groups)?;
            slots.clear(); groups.clear(); group_bytes = 0;
        }
        if bytes > ITEM_WIRE { return Err(capacity("proof representative workspace")); }
        let index = if let Some(i) = groups.iter().position(|g| g.id == row.proof_id) {
            ensure!(groups[i].source == row.source && groups[i].basis == row.price_basis, "proof source/basis mismatch"); i
        } else {
            group_bytes += bytes;
            groups.push(Group { id: row.proof_id.clone(), source: row.source.clone(), basis: row.price_basis.clone() }); groups.len()-1
        };
        let content = row.content_hash();
        ensure!(row.row_hash == sha(format!("{content}{}", row.proof_id).as_bytes()), "row_hash mismatch");
        let mut hash = [0;32]; hex::decode_to_slice(&content, &mut hash)?;
        slots.push(Slot { hash, ordinal: ordinal as u64, group: index as u32, found: 0 }); Ok(())
    })?;
    check_block(root, coordinate, &mut slots, &groups)?;
    ensure!(visited.as_ref().is_none_or(|v| v.iter().all(|v| *v)), "WAL proof absent from CSV");
    Ok(n)
}
fn check_block(root: &str, coordinate: &str, slots: &mut [Slot], groups: &[Group]) -> Result<()> {
    slots.sort_unstable_by(|a,b| (a.group, a.hash).cmp(&(b.group,b.hash)));
    for (index, group) in groups.iter().enumerate() {
        let start = slots.partition_point(|s| s.group < index as u32);
        let end = slots.partition_point(|s| s.group <= index as u32);
        crate::candle_provenance::stream::verify_proof(root, coordinate, &group.id, &group.source, &group.basis, &mut slots[start..end])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boot_fast_streaming_csv_uses_open_inode_and_rejects_late_hash_failure() {
        let root = std::env::temp_dir().join(format!("boot-csv-{}", crate::candle_wal::tx_id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("input.csv");
        let first = Row::legacy(crate::candle::Candle::new(100,1.,2.,1.,2.,1.)).encode();
        let second = Row::legacy(crate::candle::Candle::new(200,1.,2.,1.,2.,1.)).encode();
        std::fs::write(&path, &first).unwrap();
        let mut source = Rows::open(&path, &sha(first.as_bytes())).unwrap();
        let replacement = root.join("new.csv"); std::fs::write(&replacement, &second).unwrap(); std::fs::rename(replacement, &path).unwrap();
        assert_eq!(source.visit(|row,_| { assert_eq!(row.candle.ts,100); Ok(()) }).unwrap(),1);
        let mut wrong = Rows::open(&path, &sha(first.as_bytes())).unwrap();
        assert!(wrong.visit(|_,_| Ok(())).unwrap_err().to_string().contains("hash mismatch"));
        let crlf = first.replace('\n',"\r\n"); std::fs::write(&path,&crlf).unwrap();
        let mut source = Rows::open(&path,&sha(crlf.as_bytes())).unwrap(); assert_eq!(source.visit(|_,_|Ok(())).unwrap(),1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
