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
    hashes: &mut [([u8; 32], u64)],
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
    // Number dates once. Their small directory is charged with the existing
    // date summaries; a window never scans the full image once per date.
    let total = source.visit(|row, _| {
        let date = date_key(row)?;
        if !result.dates.contains_key(&date) {
            result.insert(
                date,
                Observation {
                    count: 0,
                    attributed: true,
                    hashes: String::new(),
                    proof: String::new(),
                },
            )?;
        }
        Ok(())
    })?;
    let dates: Vec<_> = result.dates.keys().cloned().collect();
    let index = |row: &Row| -> Result<usize> {
        dates
            .binary_search(&date_key(row)?)
            .map_err(|_| anyhow::anyhow!("projection date changed between passes"))
    };
    type HashKey = (usize, [u8; 32], u64, bool);
    let window_cap = BLOCK * std::mem::size_of::<Slot>() / std::mem::size_of::<HashKey>();
    let mut after = None;
    let mut processed = 0;
    let mut current_date = None;
    let mut hasher = Sha256::new();
    let mut first = true;
    while processed < total {
        let mut window: BinaryHeap<HashKey> = BinaryHeap::with_capacity(window_cap);
        source.visit(|row, ordinal| {
            let mut hash = [0; 32];
            hex::decode_to_slice(&row.row_hash, &mut hash)?;
            let key = (
                index(row)?,
                hash,
                ordinal as u64,
                row.source != "legacy_unattributed",
            );
            if after.is_some_and(|a| key <= a) {
                return Ok(());
            }
            if window.len() < window_cap {
                window.push(key);
            } else if window.peek().is_some_and(|max| &key < max) {
                *window.peek_mut().unwrap() = key;
            }
            Ok(())
        })?;
        ensure!(!window.is_empty(), "projection row window made no progress");
        let ordered = window.into_sorted_vec();
        after = ordered.last().copied();
        processed += ordered.len();
        for (date, hash, _, attributed) in ordered {
            if current_date != Some(date) {
                if let Some(previous) = current_date {
                    result.dates.get_mut(&dates[previous]).unwrap().hashes =
                        hex::encode(hasher.finalize_reset());
                }
                current_date = Some(date);
                first = true;
            }
            add_hash(&mut hasher, &hex::encode(hash), &mut first);
            let entry = result.dates.get_mut(&dates[date]).unwrap();
            entry.count += 1;
            entry.attributed &= attributed;
        }
    }
    if let Some(date) = current_date {
        result.dates.get_mut(&dates[date]).unwrap().hashes = hex::encode(hasher.finalize());
    }
    // Select distinct (date, proof) pairs globally. D dates sharing a proof fit
    // in one scan rather than D separate scans; duplicates across windows are
    // excluded by the pair cursor, while row-hash duplicates kept their ordinal.
    let mut after: Option<(usize, String)> = None;
    let mut current_date = None;
    let mut hasher = Sha256::new();
    let mut first = true;
    let mut count = 0;
    let mut only = String::new();
    loop {
        let mut window: BTreeSet<(usize, String)> = BTreeSet::new();
        source.visit(|row, _| {
            let date = index(row)?;
            let key = (date, row.proof_id.as_str());
            if after.as_ref().is_some_and(|a| key <= (a.0, a.1.as_str())) {
                return Ok(());
            }
            if window.len() < PROOFS
                || window
                    .last()
                    .is_some_and(|last| key < (last.0, last.1.as_str()))
            {
                window.insert((date, row.proof_id.clone()));
                if window.len() > PROOFS {
                    window.pop_last();
                }
            }
            Ok(())
        })?;
        if window.is_empty() {
            break;
        }
        after = window.last().cloned();
        let full = window.len() == PROOFS;
        for (date, proof) in window {
            if current_date != Some(date) {
                if let Some(previous) = current_date {
                    let digest = hex::encode(hasher.finalize_reset());
                    result.dates.get_mut(&dates[previous]).unwrap().proof = if count == 1 {
                        std::mem::take(&mut only)
                    } else {
                        digest
                    };
                }
                current_date = Some(date);
                first = true;
                count = 0;
            }
            add_hash(&mut hasher, &proof, &mut first);
            only = proof;
            count += 1;
        }
        if !full {
            break;
        }
    }
    if let Some(date) = current_date {
        result.dates.get_mut(&dates[date]).unwrap().proof = if count == 1 {
            only
        } else {
            hex::encode(hasher.finalize())
        };
    }
    Ok(result)
}
