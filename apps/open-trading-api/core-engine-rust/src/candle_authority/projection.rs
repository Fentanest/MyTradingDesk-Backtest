//! Date summaries shared by slice writers and file-backed redo. Normal ordered
//! dates need one pass; unordered/oversized dates use bounded selection windows.
use super::*;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

pub(crate) struct Observation {
    pub count: usize,
    pub attributed: bool,
    pub hashes: String,
    pub proof: String,
}
pub(crate) struct Summary {
    pub dates: BTreeMap<String, Observation>,
    _memory: Option<crate::series_ledger_store::owner::Ticket>,
    cap: usize,
}
impl Summary {
    fn new(root: &str) -> Result<Self> {
        let owner = if Path::new(root).is_absolute() {
            match StoreHandle::for_registered_root(Path::new(root)) {
                Ok(owner) => Some(owner),
                Err(error)
                    if error.kind == ErrorKind::OwnerMismatch
                        && error.detail == "root is not registered" =>
                {
                    None
                }
                Err(error) => return Err(error.into()),
            }
        } else {
            None
        };
        Ok(Self {
            dates: BTreeMap::new(),
            _memory: owner.as_ref().map(|o| o.transient.reserve(0)).transpose()?,
            cap: owner.map_or(16_384, |o| o.caps.max_coordinate_dates),
        })
    }
    fn insert(&mut self, date: String, entry: Observation) -> Result<()> {
        if self.dates.len() >= self.cap {
            return Err(capacity("coordinate dates cap"));
        }
        if let Some(ticket) = &mut self._memory {
            ticket.grow(1024)?;
        }
        self.dates.insert(date, entry);
        Ok(())
    }
}
const PROOFS: usize = 4096;
fn add_hash(hash: &mut Sha256, value: &str, first: &mut bool) {
    if !*first {
        hash.update(b"|");
    }
    hash.update(value.as_bytes());
    *first = false;
}
fn finish(
    hashes: &mut Vec<([u8; 32], u64)>,
    proofs: &BTreeSet<String>,
    attributed: bool,
) -> Observation {
    hashes.sort_unstable();
    let mut hash = Sha256::new();
    let mut first = true;
    for (row, _) in hashes.iter() {
        add_hash(&mut hash, &hex::encode(row), &mut first);
    }
    let proof = if proofs.len() == 1 {
        proofs.first().unwrap().clone()
    } else {
        let mut h = Sha256::new();
        let mut first = true;
        for p in proofs {
            add_hash(&mut h, p, &mut first);
        }
        hex::encode(h.finalize())
    };
    Observation {
        count: hashes.len(),
        attributed,
        hashes: hex::encode(hash.finalize()),
        proof,
    }
}
pub(crate) fn summarize(
    root: &str,
    source: &mut Rows<'_>,
    date_key: impl Fn(&Row) -> Result<String>,
) -> Result<Summary> {
    let _workspace = reserve(root)?;
    let mut result = Summary::new(root)?;
    let mut current: Option<String> = None;
    let mut hashes = Vec::with_capacity(BLOCK);
    let mut proofs = BTreeSet::new();
    let mut attributed = true;
    let mut fallback = false;
    source.visit(|row, ordinal| {
        if fallback {
            return Ok(());
        }
        let date = date_key(row)?;
        if current.as_ref().is_some_and(|prev| prev > &date) {
            fallback = true;
            return Ok(());
        }
        if current.as_ref().is_some_and(|prev| prev != &date) {
            result.insert(
                current.take().unwrap(),
                finish(&mut hashes, &proofs, attributed),
            )?;
            hashes.clear();
            proofs.clear();
            attributed = true;
        }
        current = Some(date);
        if hashes.len() == BLOCK || (!proofs.contains(&row.proof_id) && proofs.len() == PROOFS) {
            fallback = true;
            return Ok(());
        }
        let mut hash = [0; 32];
        hex::decode_to_slice(&row.row_hash, &mut hash)?;
        hashes.push((hash, ordinal as u64));
        proofs.insert(row.proof_id.clone());
        attributed &= row.source != "legacy_unattributed";
        Ok(())
    })?;
    if !fallback {
        if let Some(date) = current {
            result.insert(date, finish(&mut hashes, &proofs, attributed))?;
        }
        return Ok(result);
    }
    // Reject the entire tentative fast-pass result before selecting any window.
    drop(result);
    drop(hashes);
    drop(proofs);
    let mut result = Summary::new(root)?;
    let mut previous_date: Option<String> = None;
    loop {
        let mut next: Option<String> = None;
        source.visit(|row, _| {
            let d = date_key(row)?;
            if previous_date.as_ref().is_none_or(|p| &d > p) && next.as_ref().is_none_or(|n| &d < n)
            {
                next = Some(d);
            }
            Ok(())
        })?;
        let Some(date) = next else { break };
        let mut after = None;
        let mut hasher = Sha256::new();
        let mut first = true;
        let mut count = 0usize;
        let mut attributed = true;
        loop {
            let mut window = BinaryHeap::with_capacity(BLOCK);
            source.visit(|row, ordinal| {
                if date_key(row)? != date {
                    return Ok(());
                }
                attributed &= row.source != "legacy_unattributed";
                let mut h = [0; 32];
                hex::decode_to_slice(&row.row_hash, &mut h)?;
                let key = (h, ordinal as u64);
                if after.is_some_and(|a| key <= a) {
                    return Ok(());
                }
                if window.len() < BLOCK {
                    window.push(key);
                } else if window.peek().is_some_and(|max| &key < max) {
                    *window.peek_mut().unwrap() = key;
                }
                Ok(())
            })?;
            if window.is_empty() {
                break;
            }
            let ordered = window.into_sorted_vec();
            after = ordered.last().copied();
            for (h, _) in &ordered {
                add_hash(&mut hasher, &hex::encode(h), &mut first);
            }
            count += ordered.len();
            if ordered.len() < BLOCK {
                break;
            }
        }
        let mut after_proof: Option<String> = None;
        let mut ph = Sha256::new();
        let mut pfirst = true;
        let mut proof_count = 0;
        let mut only = String::new();
        loop {
            let mut window = BTreeSet::new();
            source.visit(|row, _| {
                if date_key(row)? != date
                    || after_proof.as_ref().is_some_and(|a| &row.proof_id <= a)
                {
                    return Ok(());
                }
                if window.len() < PROOFS || window.last().is_some_and(|last| &row.proof_id < last) {
                    window.insert(row.proof_id.clone());
                    if window.len() > PROOFS {
                        window.pop_last();
                    }
                }
                Ok(())
            })?;
            if window.is_empty() {
                break;
            }
            after_proof = window.last().cloned();
            for p in &window {
                add_hash(&mut ph, p, &mut pfirst);
                only = p.clone();
                proof_count += 1;
            }
            if window.len() < PROOFS {
                break;
            }
        }
        let proof = if proof_count == 1 {
            only
        } else {
            hex::encode(ph.finalize())
        };
        result.insert(
            date.clone(),
            Observation {
                count,
                attributed,
                hashes: hex::encode(hasher.finalize()),
                proof,
            },
        )?;
        previous_date = Some(date);
    }
    Ok(result)
}
