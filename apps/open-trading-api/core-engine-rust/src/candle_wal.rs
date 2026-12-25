//! M2: typed runtime permits precede mutation and dispatch to exactly one ledger writer.
//! Pure frame decoding is shared; legacy repair requires old admission, while an
//! active physical-v2 store settles a proven committed prior WAL before PREPARE.
//! N7-D coordinate WAL. The canonical CSV rename is the only commit point.
//! Proof -> synced unique CSV -> synced PREPARE -> rename + directory sync ->
//! synced COMMIT -> N1 series-date projection -> APPLIED. APPLIED is only a redo
//! optimization for runtime observers/writers, never a content-valid receipt.
//! Explicit startup alone classifies fully settled transactions without content
//! revalidation; unclassified transactions retain full recovery before readers.
//! A torn final frame may be removed; a valid frame after damage proves middle
//! corruption and isolates only this coordinate. Blind JSONL tail salvage and a
//! second coverage ledger were rejected. No provider client is owned here.
//! Startup cost is a low-cost classification of WAL-bearing coordinates and
//! accumulated WAL bytes, plus full evidence verification for unresolved work.
//! Full validation hashes the same bytes it parses; every streaming replay is
//! independently checked against the same expected hash.
//! The root generation remains pinned for the full startup scan, but immutable
//! metadata pages are released after each WAL coordinate so a dense journal set
//! cannot turn the page cache into an unbounded full-metadata scan.
//! N7-F readers also observe a process-local commit generation at the canonical
//! rename point. Per-symbol content/stat polling was rejected: durable directory
//! generations cover cycle boundaries, while this counter closes an in-cycle race.

use crate::candle_csv::{sha, Row};
pub(crate) mod krx_finality;
mod frames;
mod empty_wal_cleanup;
mod startup;
use crate::series_ledger_store::{
    ErrorKind, LegacyWritePermit, NewWritePermit, ProjectionCheck, ReadView, RuntimeWritePermit,
    StoreError, StoreHandle, StoreSelection,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, OpenOptions},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        LazyLock, Mutex,
    },
    time::Instant,
};

pub mod write_admission {
    //! N15-F admission precedes any OHLCV extraction or filesystem mutation.
    //! Purpose survives provider attribution, merging and the final WAL check.
    //! This is a closed set of input types, not a source-string allowlist.
    use crate::{
        candle::Candle, candle_csv::Row,
        us_candle_store::session_display_candle::SessionDisplayCandle,
    };
    use anyhow::{bail, Result};
    use std::borrow::Cow;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum WritePurpose {
        ProviderCollection,
        StoredRows,
        DisplayOnly,
    }

    mod sealed {
        pub trait StoredElement {}
        impl StoredElement for crate::candle::Candle {}
        impl StoredElement for crate::candle_csv::Row {}
    }

    pub trait StoredElement: sealed::StoredElement + Clone {
        const IS_CANDLE: bool;
    }
    impl StoredElement for Candle {
        const IS_CANDLE: bool = true;
    }
    impl StoredElement for Row {
        const IS_CANDLE: bool = false;
    }

    enum Input<'a, T: StoredElement> {
        Persistent(Cow<'a, [T]>),
        DisplayOnly(&'a SessionDisplayCandle),
    }

    /// Fields are private: callers cannot relabel a display as provider or legacy.
    pub struct WriteInput<'a, T: StoredElement> {
        purpose: WritePurpose,
        pub(crate) replace_image: bool,
        input: Input<'a, T>,
    }

    impl<'a, T: StoredElement> From<Cow<'a, [T]>> for WriteInput<'a, T> {
        fn from(rows: Cow<'a, [T]>) -> Self {
            Self {
                replace_image: false,
                purpose: if T::IS_CANDLE {
                    WritePurpose::ProviderCollection
                } else {
                    WritePurpose::StoredRows
                },
                input: Input::Persistent(rows),
            }
        }
    }
    impl<'a, T: StoredElement> From<&'a [T]> for WriteInput<'a, T> {
        fn from(rows: &'a [T]) -> Self {
            Cow::Borrowed(rows).into()
        }
    }
    impl<'a, T: StoredElement> From<&'a Vec<T>> for WriteInput<'a, T> {
        fn from(rows: &'a Vec<T>) -> Self {
            rows.as_slice().into()
        }
    }
    impl<'a, T: StoredElement, const N: usize> From<&'a [T; N]> for WriteInput<'a, T> {
        fn from(rows: &'a [T; N]) -> Self {
            rows.as_slice().into()
        }
    }
    impl<T: StoredElement> From<Vec<T>> for WriteInput<'_, T> {
        fn from(rows: Vec<T>) -> Self {
            Cow::<[T]>::Owned(rows).into()
        }
    }
    impl<'a, T: StoredElement> From<&'a SessionDisplayCandle> for WriteInput<'a, T> {
        fn from(display: &'a SessionDisplayCandle) -> Self {
            Self {
                replace_image: false,
                purpose: WritePurpose::DisplayOnly,
                input: Input::DisplayOnly(display),
            }
        }
    }

    impl<'a, T: StoredElement> WriteInput<'a, T> {
        pub(super) fn admit(&self) -> Result<&[T]> {
            match (&self.purpose, &self.input) {
                (_, Input::DisplayOnly(display)) => bail!(
                    "display_only: {} {:?} cannot enter candle storage",
                    display.identity.symbol,
                    display.bar_kind
                ),
                (WritePurpose::DisplayOnly, _) => bail!("display_only: write purpose refused"),
                (WritePurpose::ProviderCollection, Input::Persistent(rows)) => Ok(rows),
                (WritePurpose::StoredRows, Input::Persistent(rows)) if !T::IS_CANDLE => Ok(rows),
                (WritePurpose::StoredRows, _) => bail!("write purpose/input type mismatch"),
            }
        }

        /// Only an admitted input can carry its purpose through an internal row
        /// transformation. It never extracts OHLCV from a display object.
        pub(super) fn with_rows(&self, rows: Vec<Row>) -> Result<WriteInput<'static, Row>> {
            self.admit()?;
            Ok(WriteInput {
                purpose: self.purpose,
                replace_image: self.replace_image,
                input: Input::Persistent(Cow::Owned(rows)),
            })
        }

        pub(super) fn take_rows(&mut self) -> Result<Vec<T>> {
            self.admit()?;
            match &mut self.input {
                Input::Persistent(rows) => Ok(std::mem::take(rows).into_owned()),
                Input::DisplayOnly(_) => unreachable!("admission rejected display"),
            }
        }
    }

    // US admission needs the same checks before creating provenance files.
    impl WriteInput<'_, Candle> {
        pub(crate) fn candles(&self) -> Result<&[Candle]> {
            self.admit()
        }
        pub(crate) fn attributed(&self, rows: Vec<Row>) -> Result<WriteInput<'static, Row>> {
            self.with_rows(rows)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn n15_r2_purpose_and_input_are_independent_guards() {
            let rows = vec![Row::legacy(Candle::new(1, 1.0, 1.0, 1.0, 1.0, 0.0))];
            let input = WriteInput {
                replace_image: false,
                purpose: WritePurpose::DisplayOnly,
                input: Input::Persistent(Cow::Owned(rows)),
            };
            assert!(input
                .admit()
                .unwrap_err()
                .to_string()
                .contains("display_only"));
            let mismatch: WriteInput<'_, Candle> = WriteInput {
                replace_image: false,
                purpose: WritePurpose::StoredRows,
                input: Input::Persistent(Cow::Borrowed(&[])),
            };
            assert!(mismatch
                .admit()
                .unwrap_err()
                .to_string()
                .contains("mismatch"));
        }
    }
}
use write_admission::WriteInput;

const MAGIC: &[u8; 4] = b"NCW2";
const HEADER: usize = 40;
const MAX_FRAME: usize = 64 * 1024 * 1024;
static SEQ: AtomicU64 = AtomicU64::new(0);

/// Keep the cause prefix for diagnostics without echoing an unbounded input value.
pub(crate) fn bounded_error_chain(error: &anyhow::Error) -> String {
    const LIMIT: usize = 512;
    let chain = format!("{error:#}");
    if chain.len() <= LIMIT {
        return chain;
    }
    let mut end = LIMIT - 3;
    while !chain.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &chain[..end])
}

/// Bounded async backoff for pre-commit `GenerationBusy` retries in runtime
/// candle merge writers (`us_candle_store`, `candle_store`, `candle_ingestion`).
pub(crate) const PRE_COMMIT_BUSY_BACKOFF_MS: [u64; 4] = [50, 150, 300, 600];
const READ_VIEW_BUSY_BACKOFF_MS: [u64; 3] = [10, 20, 40];

/// Attached strictly before the WAL callback begins (`!wal_started && !committed`)
/// when a `StoreError::GenerationBusy` prevents admission or projection setup.
/// Any failure after WAL staging/rename/commit starts — including `committed=true`
/// projection failures — never carries this marker and is never retried.
#[derive(Debug)]
struct PreCommitGenerationBusy(String);

impl std::fmt::Display for PreCommitGenerationBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub(crate) fn is_pre_commit_generation_busy(error: &anyhow::Error) -> bool {
    error.downcast_ref::<PreCommitGenerationBusy>().is_some() && is_generation_busy(error)
}

fn is_generation_busy(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<StoreError>()
        .is_some_and(|e| e.kind == ErrorKind::GenerationBusy)
        || error.chain().any(|cause| {
            cause
                .downcast_ref::<StoreError>()
                .is_some_and(|e| e.kind == ErrorKind::GenerationBusy)
        })
}

/// Typed transient contention only: a busy parser/generation or an active
/// in-process projection. Real damage never matches.
pub(crate) fn is_transient_read_contention(error: &anyhow::Error) -> bool {
    is_generation_busy(error)
        || error.downcast_ref::<TransientRecoveryPending>().is_some()
        || error
            .chain()
            .any(|cause| cause.downcast_ref::<TransientRecoveryPending>().is_some())
}

/// Single-layer bounded retry of transient read contention, sharing the
/// `READ_VIEW_BUSY_BACKOFF_MS` contract. Any other error returns immediately.
fn retry_transient_read_contention<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    for delay_ms in READ_VIEW_BUSY_BACKOFF_MS {
        match f() {
            Err(error) if is_transient_read_contention(&error) => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            result => return result,
        }
    }
    f()
}

fn is_capacity_exceeded(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<StoreError>()
            .is_some_and(|e| e.kind == ErrorKind::CapacityExceeded)
    })
}

fn tag_pre_commit_busy<T>(result: Result<T>) -> Result<T> {
    result.map_err(|error| {
        if is_generation_busy(&error) && error.downcast_ref::<PreCommitGenerationBusy>().is_none() {
            let msg = error.to_string();
            error.context(PreCommitGenerationBusy(msg))
        } else {
            error
        }
    })
}

/// Typed marker for active in-process projection pending states so readers can
/// distinguish transient concurrent writes from durable `recovery_conflict` damage.
#[derive(Debug)]
pub(crate) struct TransientRecoveryPending(pub String);

impl std::fmt::Display for TransientRecoveryPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TransientRecoveryPending {}

/// Sampled before a read begins; `torn` then proves whether a commit on exactly
/// this coordinate was active, started, or finished during the read.
struct ReadStamp {
    active: bool,
    seq: u64,
}
impl ReadStamp {
    fn sample(owner: &StoreHandle, c: &str) -> Self {
        let seq = owner.coordinate_commit_seq(c);
        Self {
            active: is_active_projection_pending(owner, c),
            seq,
        }
    }
    fn torn(&self, owner: &StoreHandle, c: &str) -> bool {
        self.active
            || is_active_projection_pending(owner, c)
            || owner.coordinate_commit_seq(c) != self.seq
    }
}

fn is_active_projection_pending(owner: &StoreHandle, c: &str) -> bool {
    owner.is_commit_active(c)
        || owner.coordinate_projection_busy(c)
}

fn retry_store_busy<T>(
    retry_busy: bool,
    mut f: impl FnMut() -> crate::series_ledger_store::Result<T>,
) -> crate::series_ledger_store::Result<T> {
    if !retry_busy {
        return f();
    }
    for delay_ms in READ_VIEW_BUSY_BACKOFF_MS {
        match f() {
            Err(error) if error.kind == ErrorKind::GenerationBusy => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            result => return result,
        }
    }
    f()
}

pub(crate) fn retry_store_busy_read<T>(
    f: impl FnMut() -> crate::series_ledger_store::Result<T>,
) -> crate::series_ledger_store::Result<T> {
    retry_store_busy(true, f)
}

/// Read-only: one `ReadView` with the same bounded `[10, 20, 40]` ms busy retry
/// the batch checker uses (summary incremental gate).
pub(crate) fn open_read_view_with_retry(owner: &std::sync::Arc<StoreHandle>) -> Result<ReadView> {
    Ok(retry_store_busy_read(|| owner.try_read_view())?)
}

const VERIFIED_RECEIPT_CACHE_CAPACITY: usize = 32_768;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct VerifiedReceiptKey {
    canonical_root: String,
    coordinate: String,
    ledger_epoch: String,
    payload_ref: String,
    eligibility_digest: String,
    raw_payload_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VerifiedReceipt {
    receipt: Option<crate::series_ledger_store::format::ProjectionReceiptV2>,
    receipt_binding: crate::series_ledger_store::reader::ReceiptBinding,
}

/// Exact single-entry LRU. A full cache retires only the oldest key instead
/// of clearing the whole working set on every capacity crossing.
struct VerifiedReceiptCache {
    clock: u64,
    entries: HashMap<VerifiedReceiptKey, (VerifiedReceipt, u64)>,
    lru: BTreeMap<u64, VerifiedReceiptKey>,
}
impl VerifiedReceiptCache {
    fn new() -> Self {
        Self {
            clock: 0,
            entries: HashMap::new(),
            lru: BTreeMap::new(),
        }
    }
    fn get(&mut self, key: &VerifiedReceiptKey) -> Option<VerifiedReceipt> {
        let old_tick = self.entries.get(key).map(|(_, tick)| *tick)?;
        let value = self.entries.get(key).map(|(value, _)| value.clone())?;
        self.clock += 1;
        let tick = self.clock;
        self.lru.remove(&old_tick);
        if let Some((_, current)) = self.entries.get_mut(key) {
            *current = tick;
        }
        self.lru.insert(tick, key.clone());
        Some(value)
    }
    fn insert(&mut self, key: VerifiedReceiptKey, value: VerifiedReceipt, capacity: usize) {
        if capacity == 0 {
            return;
        }
        if let Some((_, old_tick)) = self.entries.remove(&key) {
            self.lru.remove(&old_tick);
        } else if self.entries.len() >= capacity {
            if let Some((_, oldest)) = self.lru.pop_first() {
                self.entries.remove(&oldest);
            }
        }
        self.clock += 1;
        let tick = self.clock;
        self.lru.insert(tick, key.clone());
        self.entries.insert(key, (value, tick));
    }
    fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
    }
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

static VERIFIED_COORDINATE_RECEIPTS: LazyLock<Mutex<VerifiedReceiptCache>> =
    LazyLock::new(|| Mutex::new(VerifiedReceiptCache::new()));

#[cfg(test)]
thread_local! {
    pub(crate) static VERIFIED_RECEIPT_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static VERIFIED_RECEIPT_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Validate a coordinate's ledger receipt against the exact on-disk payload
/// bytes. On a warm hit for the same `(root, coordinate, epoch, payload_ref,
/// eligibility, raw_payload_sha256)`, the payload bytes have already passed
/// `decode_coordinate` + `validate_coordinate`, so we avoid reparsing the
/// multi-megabyte coordinate JSON and avoid acquiring `h.parse`.
fn verified_coordinate_receipt(
    view: &ReadView,
    c: &str,
    retry_busy: bool,
) -> Result<Option<VerifiedReceipt>> {
    let Some(entry) = retry_store_busy(retry_busy, || view.metadata_entry(c))? else {
        return Ok(None);
    };
    let active = view.active().context("physical ledger active missing")?;
    let raw_payload_sha256 = view.payload_sha256(&entry.payload_ref)?;
    let eligibility_digest = crate::series_ledger_store::format::sha(
        &crate::series_ledger_store::format::encode(&entry.eligibility)?,
    );
    let key = VerifiedReceiptKey {
        canonical_root: view.handle().audit_root().to_owned(),
        coordinate: c.to_owned(),
        ledger_epoch: active.ledger_epoch.clone(),
        payload_ref: entry.payload_ref.clone(),
        eligibility_digest,
        raw_payload_sha256,
    };
    let cached = VERIFIED_COORDINATE_RECEIPTS
        .lock()
        .map_err(|_| anyhow::anyhow!("verified_receipt_lock_unavailable"))?
        .get(&key);
    if let Some(verified) = cached {
        #[cfg(test)]
        VERIFIED_RECEIPT_HITS.with(|count| count.set(count.get() + 1));
        return Ok(Some(verified));
    }
    #[cfg(test)]
    VERIFIED_RECEIPT_MISSES.with(|count| count.set(count.get() + 1));
    let coordinate = retry_store_busy(retry_busy, || view.coordinate(c))?;
    let verified = VerifiedReceipt {
        receipt: coordinate.envelope.projection_receipt,
        receipt_binding: coordinate.receipt_binding,
    };
    let insert_key = VerifiedReceiptKey {
        raw_payload_sha256: coordinate.payload_sha256,
        ..key
    };
    let mut cache = VERIFIED_COORDINATE_RECEIPTS
        .lock()
        .map_err(|_| anyhow::anyhow!("verified_receipt_lock_unavailable"))?;
    cache.insert(insert_key, verified.clone(), VERIFIED_RECEIPT_CACHE_CAPACITY);
    drop(cache);
    Ok(Some(verified))
}

/// Seed the verified receipt cache with the exact binding of the payload bytes
/// atomically written and fsynced by a successful commit. The cache hit still
/// re-hashes the on-disk payload before reuse, so any tamper misses and falls
/// back to the full `view.coordinate` validation.
pub(crate) fn seed_verified_coordinate_receipt(
    root_handle: &StoreHandle,
    coordinate: &str,
    epoch: &str,
    meta: &crate::series_ledger_store::writer::CommittedReceiptMeta,
) {
    let key = VerifiedReceiptKey {
        canonical_root: root_handle.audit_root().to_owned(),
        coordinate: coordinate.to_owned(),
        ledger_epoch: epoch.to_owned(),
        payload_ref: meta.payload_ref.clone(),
        eligibility_digest: meta.eligibility_digest.clone(),
        raw_payload_sha256: meta.payload_sha256.clone(),
    };
    let verified = VerifiedReceipt {
        receipt: Some(meta.receipt.clone()),
        receipt_binding: crate::series_ledger_store::reader::ReceiptBinding::Bound,
    };
    if let Ok(mut cache) = VERIFIED_COORDINATE_RECEIPTS.lock() {
        cache.insert(key, verified, VERIFIED_RECEIPT_CACHE_CAPACITY);
    }
}

const VERIFIED_WAL_CACHE_MAX_ENTRIES: usize = 1_024;
const VERIFIED_WAL_CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
const VERIFIED_WAL_CACHE_MAX_ENTRY_BYTES: usize = 64 * 1024;
const VERIFIED_WAL_CACHE_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const VERIFIED_WAL_CACHE_MAX_PROOFS: usize = 4_096;

#[derive(Clone, Debug)]
struct CachedWalState {
    prepare: Option<Record>,
    committed: bool,
    applied: bool,
    replacement_aborted: bool,
    last_applied: bool,
    last_applied_tx: Option<String>,
    memory_bytes: Option<(usize, usize)>,
}

struct CachedWalEntry {
    verified_len: u64,
    prefix_sha256: String,
    state: CachedWalState,
    approx_bytes: usize,
}

struct VerifiedWalStateCache {
    clock: u64,
    entries: HashMap<PathBuf, (CachedWalEntry, u64)>,
    lru: BTreeMap<u64, PathBuf>,
    total_bytes: usize,
}

impl VerifiedWalStateCache {
    fn new() -> Self {
        Self {
            clock: 0,
            entries: HashMap::new(),
            lru: BTreeMap::new(),
            total_bytes: 0,
        }
    }
    fn get(&mut self, path: &Path) -> Option<(u64, String, CachedWalState)> {
        let old_tick = self.entries.get(path).map(|(_, tick)| *tick)?;
        let (verified_len, prefix_sha256, state) = {
            let (entry, _) = self.entries.get(path)?;
            (entry.verified_len, entry.prefix_sha256.clone(), entry.state.clone())
        };
        self.clock += 1;
        let tick = self.clock;
        self.lru.remove(&old_tick);
        if let Some((_, current)) = self.entries.get_mut(path) {
            *current = tick;
        }
        self.lru.insert(tick, path.to_path_buf());
        Some((verified_len, prefix_sha256, state))
    }
    fn remove(&mut self, path: &Path) {
        if let Some((old, tick)) = self.entries.remove(path) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
            self.lru.remove(&tick);
        }
    }
    fn remove_if_matches(&mut self, path: &Path, verified_len: u64, prefix_sha256: &str) {
        if self.entries.get(path).is_some_and(|(entry, _)| {
            entry.verified_len == verified_len && entry.prefix_sha256 == prefix_sha256
        }) {
            self.remove(path);
        }
    }
    fn insert(
        &mut self,
        path: PathBuf,
        verified_len: u64,
        prefix_sha256: String,
        state: CachedWalState,
        approx_bytes: usize,
    ) {
        if approx_bytes > VERIFIED_WAL_CACHE_MAX_ENTRY_BYTES {
            return;
        }
        self.remove(&path);
        while self.entries.len() >= VERIFIED_WAL_CACHE_MAX_ENTRIES
            || self.total_bytes.saturating_add(approx_bytes) > VERIFIED_WAL_CACHE_MAX_BYTES
        {
            let Some((&old_tick, old_path)) = self.lru.iter().next() else {
                break;
            };
            let old_path = old_path.clone();
            self.lru.remove(&old_tick);
            if let Some((old, _)) = self.entries.remove(&old_path) {
                self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
            }
        }
        self.clock += 1;
        let tick = self.clock;
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.entries.insert(
            path.clone(),
            (
                CachedWalEntry {
                    verified_len,
                    prefix_sha256,
                    state,
                    approx_bytes,
                },
                tick,
            ),
        );
        self.lru.insert(tick, path);
    }
    fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.total_bytes = 0;
    }
}

static VERIFIED_WAL_STATES: LazyLock<Mutex<VerifiedWalStateCache>> =
    LazyLock::new(|| Mutex::new(VerifiedWalStateCache::new()));

#[cfg(test)]
thread_local! {
    pub(crate) static VERIFIED_WAL_CACHE_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static VERIFIED_WAL_CACHE_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn clear_verified_wal_cache() {
    if let Ok(mut cache) = VERIFIED_WAL_STATES.lock() {
        cache.clear();
    }
}

#[cfg(test)]
pub(crate) fn verified_wal_cache_counts() -> (usize, usize) {
    VERIFIED_WAL_CACHE_HITS.with(|hits| {
        VERIFIED_WAL_CACHE_MISSES.with(|misses| (hits.get(), misses.get()))
    })
}

#[cfg(test)]
pub(crate) fn reset_verified_wal_cache_counts() {
    VERIFIED_WAL_CACHE_HITS.with(|hits| hits.set(0));
    VERIFIED_WAL_CACHE_MISSES.with(|misses| misses.set(0));
}

fn wal_state_from_transaction(state: &startup::Transaction) -> CachedWalState {
    CachedWalState {
        prepare: state.prepare.clone(),
        committed: state.committed,
        applied: state.applied,
        replacement_aborted: state.replacement_aborted,
        last_applied: state.last_applied,
        last_applied_tx: state.last_applied_tx.clone(),
        memory_bytes: state
            .memory
            .as_ref()
            .map(|(frame, decode)| (frame.bytes(), decode.bytes())),
    }
}

fn cached_wal_estimated_bytes(path: &Path, state: &CachedWalState) -> usize {
    let mut bytes = std::mem::size_of::<CachedWalEntry>()
        .saturating_add(std::mem::size_of::<PathBuf>())
        .saturating_add(128)
        .saturating_add(path.as_os_str().len());
    if let Some(Record::Prepare {
        tx_id,
        coordinate,
        old_sha,
        new_sha,
        proof_ids,
        temp_name,
        ..
    }) = &state.prepare
    {
        if proof_ids.len() > VERIFIED_WAL_CACHE_MAX_PROOFS {
            return usize::MAX;
        }
        bytes = bytes
            .saturating_add(tx_id.len())
            .saturating_add(coordinate.len())
            .saturating_add(new_sha.len())
            .saturating_add(temp_name.len())
            .saturating_add(old_sha.as_ref().map_or(0, String::len));
        for proof_id in proof_ids {
            bytes = bytes.saturating_add(proof_id.len()).saturating_add(32);
        }
    }
    if let Some(tx) = &state.last_applied_tx {
        bytes = bytes.saturating_add(tx.len());
    }
    bytes
}

fn wal_decoded_from_state(
    state: CachedWalState,
    memory: Option<(
        crate::series_ledger_store::owner::Ticket,
        crate::series_ledger_store::owner::Ticket,
    )>,
) -> startup::Decoded {
    startup::Decoded::Complete(Box::new(startup::Transaction {
        prepare: state.prepare,
        committed: state.committed,
        applied: state.applied,
        replacement_aborted: state.replacement_aborted,
        last_applied: state.last_applied,
        last_applied_tx: state.last_applied_tx,
        memory,
    }))
}

fn hash_wal_file_plain(path: &Path, expected_len: u64) -> Option<String> {
    use sha2::{Digest, Sha256};
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != expected_len {
        return None;
    }
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64)?;
        if total > expected_len {
            return None;
        }
        hasher.update(&buf[..n]);
    }
    if total != expected_len {
        return None;
    }
    if reader.get_ref().metadata().ok()?.len() != expected_len {
        return None;
    }
    Some(hex::encode(hasher.finalize()))
}

fn full_wal_transaction_cached(path: &Path, view: &ReadView) -> Result<startup::Decoded> {
    let file_len_before = std::fs::metadata(path).ok().map(|meta| meta.len());
    let decoded = startup::transaction(path, view)?;
    if let startup::Decoded::Complete(state) = &decoded {
        if let Some(file_len) = file_len_before {
            if file_len <= VERIFIED_WAL_CACHE_MAX_FILE_BYTES {
                let cached_state = wal_state_from_transaction(state);
                let approx = cached_wal_estimated_bytes(path, &cached_state);
                if approx <= VERIFIED_WAL_CACHE_MAX_ENTRY_BYTES {
                    if let Some(sha) = hash_wal_file_plain(path, file_len) {
                        if let Ok(mut cache) = VERIFIED_WAL_STATES.lock() {
                            cache.insert(
                                path.to_path_buf(),
                                file_len,
                                sha,
                                cached_state,
                                approx,
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(decoded)
}

fn try_cached_wal_transaction(
    path: &Path,
    view: &ReadView,
    verified_len: u64,
    prefix_sha256: &str,
    cached_state: CachedWalState,
) -> Option<startup::Decoded> {
    use sha2::{Digest, Sha256};
    let mut file = crate::candle_authority::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length < verified_len {
        return None;
    }
    let mut hasher = Sha256::new();
    {
        let mut reader = BufReader::with_capacity(
            64 * 1024,
            crate::boot_recovery_metrics::CountRead {
                inner: (&file).take(verified_len),
                source: crate::boot_recovery_metrics::Source::Wal,
            },
        );
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = reader.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            total = total.checked_add(n as u64)?;
            hasher.update(&buf[..n]);
        }
        if total != verified_len {
            return None;
        }
    }
    if hex::encode(hasher.clone().finalize()) != prefix_sha256 {
        return None;
    }
    let budget = view.authority_budget();
    if length == verified_len {
        let state = cached_state;
        let memory = match state.memory_bytes {
            Some((frame, decode)) => {
                let first = budget.reserve(frame).ok()?;
                let second = budget.reserve(decode).ok()?;
                Some((first, second))
            }
            None => None,
        };
        return Some(wal_decoded_from_state(state, memory));
    }
    if length > VERIFIED_WAL_CACHE_MAX_FILE_BYTES
        || length - verified_len > (MAX_FRAME as u64 + HEADER as u64)
    {
        return None;
    }
    let tail_len = length - verified_len;
    let tail_usize = usize::try_from(tail_len).ok()?;
    let tail_memory = budget.reserve(tail_usize.checked_mul(4)?).ok()?;
    let mut tail = vec![0u8; tail_usize];
    {
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(verified_len)).ok()?;
        let mut read = 0usize;
        let mut reader = BufReader::with_capacity(
            64 * 1024,
            crate::boot_recovery_metrics::CountRead {
                inner: (&mut file).take(tail_len),
                source: crate::boot_recovery_metrics::Source::Wal,
            },
        );
        while read < tail_usize {
            let n = reader.read(&mut tail[read..]).ok()?;
            if n == 0 {
                return None;
            }
            read += n;
        }
        if read != tail_usize {
            return None;
        }
    }
    hasher.update(&tail);
    let new_sha = hex::encode(hasher.finalize());
    // Pre-scan exact valid frame boundaries and reserve decode accounting in
    // the same shape as `frames::Frames::at` before running `decode_records`.
    let mut frames: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut at = 0usize;
    let mut decode_charge = 0usize;
    while at < tail.len() {
        if tail.len() - at < HEADER {
            return None;
        }
        let header = &tail[at..at + HEADER];
        if &header[..4] != MAGIC {
            return None;
        }
        let len = u32::from_be_bytes(header[4..8].try_into().ok()?) as usize;
        if len > MAX_FRAME || at + HEADER + len > tail.len() {
            return None;
        }
        let end = at + HEADER + len;
        let frame_bytes = &tail[at..end];
        let strings = frame_bytes.iter().filter(|b| **b == b'"').count();
        let containers = frame_bytes
            .iter()
            .filter(|b| matches!(**b, b'[' | b'{'))
            .count()
            .saturating_add(1);
        let charge = strings
            .checked_mul(std::mem::size_of::<String>())?
            .checked_mul(4)?
            .checked_add(
                containers
                    .checked_mul(std::mem::size_of::<Record>())?
                    .checked_mul(4)?,
            )?;
        decode_charge = decode_charge.checked_add(charge)?;
        let frame_memory = (end - at).checked_mul(4)?;
        frames.push((at, end, frame_memory, charge));
        at = end;
    }
    if frames.is_empty() || at != tail.len() {
        return None;
    }
    let _decode_memory = budget.reserve(decode_charge).ok()?;
    let (records, valid) = decode_records(&tail).ok()?;
    if valid != tail.len() || records.len() != frames.len() {
        return None;
    }
    let mut state = cached_state;
    let mut state_memory = match state.memory_bytes {
        Some((frame, decode)) => {
            let first = budget.reserve(frame).ok()?;
            let second = budget.reserve(decode).ok()?;
            Some((first, second))
        }
        None => None,
    };
    for (record, (start, end, frame_memory, charge)) in records.into_iter().zip(frames) {
        debug_assert_eq!(end - start, tail[start..end].len());
        state.last_applied = matches!(&record, Record::Applied { .. });
        match record {
            prepare @ Record::Prepare { .. } => {
                if state.prepare.is_some() && !state.committed && !state.replacement_aborted {
                    return None;
                }
                let first = budget.reserve(frame_memory).ok()?;
                let second = budget.reserve(charge).ok()?;
                state_memory = Some((first, second));
                state.prepare = Some(prepare);
                state.committed = false;
                state.applied = false;
                state.replacement_aborted = false;
            }
            terminal => {
                let Some(Record::Prepare { tx_id: expected, .. }) = &state.prepare else {
                    return None;
                };
                match terminal {
                    Record::Commit { tx_id } if &tx_id == expected => state.committed = true,
                    Record::Applied { tx_id } if &tx_id == expected && state.committed => {
                        state.applied = true;
                        state.last_applied_tx = Some(tx_id);
                    }
                    Record::Abort { tx_id } if &tx_id == expected && !state.committed => {
                        state.replacement_aborted = matches!(
                            state.prepare,
                            Some(Record::Prepare {
                                replace_image: true,
                                ..
                            })
                        );
                        if !state.replacement_aborted {
                            state.prepare = None;
                            state_memory = None;
                        }
                    }
                    _ => return None,
                }
            }
        }
    }
    state.memory_bytes = state_memory.as_ref().map(|(a, b)| (a.bytes(), b.bytes()));
    let approx = cached_wal_estimated_bytes(path, &state);
    if approx <= VERIFIED_WAL_CACHE_MAX_ENTRY_BYTES {
        if let Ok(mut cache) = VERIFIED_WAL_STATES.lock() {
            cache.insert(path.to_path_buf(), length, new_sha, state.clone(), approx);
        }
    }
    let _ = tail_memory;
    Some(wal_decoded_from_state(state, state_memory))
}

fn cached_wal_transaction(path: &Path, view: &ReadView) -> Result<startup::Decoded> {
    let snapshot = VERIFIED_WAL_STATES
        .lock()
        .ok()
        .and_then(|mut cache| cache.get(path));
    if let Some((verified_len, prefix_sha256, cached_state)) = snapshot {
        if let Some(decoded) = try_cached_wal_transaction(
            path,
            view,
            verified_len,
            &prefix_sha256,
            cached_state,
        ) {
            #[cfg(test)]
            VERIFIED_WAL_CACHE_HITS.with(|count| count.set(count.get() + 1));
            return Ok(decoded);
        }
        if let Ok(mut cache) = VERIFIED_WAL_STATES.lock() {
            cache.remove_if_matches(path, verified_len, &prefix_sha256);
        }
    }
    #[cfg(test)]
    VERIFIED_WAL_CACHE_MISSES.with(|count| count.set(count.get() + 1));
    full_wal_transaction_cached(path, view)
}

/// Reusable per-request `ReadView` cache entry for batch canonical verification
/// (`provider_bad_rows::CanonicalLookup`), sharing one `ReadView::open` and
/// decoded metadata page cache across all coordinates in a root.
pub(crate) enum RootReadView {
    Unregistered,
    Registered {
        owner: std::sync::Arc<StoreHandle>,
        view: Box<ReadView>,
    },
}

/// Attached only before the WAL callback starts. `committed=false` alone is
/// insufficient: rename can succeed before COMMIT append/fsync fails.
pub(crate) struct CalendarProjectionPreflight {
    pub missing_date: chrono::NaiveDate,
}

impl std::fmt::Debug for CalendarProjectionPreflight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarProjectionPreflight")
            .field("missing_date", &self.missing_date)
            .finish()
    }
}

impl std::fmt::Display for CalendarProjectionPreflight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("calendar_projection_unavailable_before_prepare")
    }
}
fn calendar_projection_preflight(
    error: &anyhow::Error,
    wal_started: bool,
) -> Option<CalendarProjectionPreflight> {
    if wal_started {
        return None;
    }
    let cause = error.downcast_ref::<StoreError>()?;
    if cause.kind != ErrorKind::StorageUnavailable || cause.io.is_some() {
        return None;
    }
    Some(CalendarProjectionPreflight {
        missing_date: cause.missing_calendar_date?,
    })
}

#[cfg(test)]
thread_local! {
    pub(crate) static COMMIT_FAULT: std::cell::RefCell<Option<(PathBuf, StoreError)>> =
        const { std::cell::RefCell::new(None) };
    /// Distinct from `COMMIT_FAULT`: fires after the COMMIT frame is durable
    /// but before physical-v2 publication, modelling a crash at the old
    /// `committed=true` boundary. `COMMIT_FAULT` itself keeps its original
    /// pre-frame meaning for the existing consumers.
    pub(crate) static AFTER_COMMIT_FAULT: std::cell::RefCell<Option<(PathBuf, StoreError)>> =
        const { std::cell::RefCell::new(None) };
    pub(crate) static STAGE2_PRE_STAGE_HOOK:
        std::cell::RefCell<Option<Box<dyn FnOnce(&Path)>>> =
        const { std::cell::RefCell::new(None) };
    static MERGE_RUNTIME_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn test_merge_runtime_reset() {
    MERGE_RUNTIME_CALLS.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn test_merge_runtime_count() -> usize {
    MERGE_RUNTIME_CALLS.with(|count| count.get())
}

#[cfg(test)]
fn after_commit_fault(wal: &Path) -> Result<()> {
    let fault = AFTER_COMMIT_FAULT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|(root, _)| wal.starts_with(root))
        {
            slot.take().map(|(_, error)| error)
        } else {
            None
        }
    });
    if let Some(error) = fault {
        return Err(error.into());
    }
    Ok(())
}
/// Process-local notification for readers holding a frozen evaluation snapshot.
/// Filesystem directory generations remain the durable proof across restarts.
static COMMIT_GENERATIONS: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
// Admission recovery must follow the committed file, not a sibling in its directory.
static FILE_COMMIT_GENERATIONS: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn file_commit_generation(path: &Path) -> u64 {
    FILE_COMMIT_GENERATIONS
        .lock()
        .unwrap()
        .get(path)
        .copied()
        .unwrap_or(0)
}

pub fn commit_generation(directory: &Path) -> u64 {
    COMMIT_GENERATIONS
        .lock()
        .unwrap()
        .get(directory)
        .copied()
        .unwrap_or(0)
}

pub(crate) fn publish_commit(path: &Path) {
    let Some(directory) = path.parent() else {
        return;
    };
    let mut generations = COMMIT_GENERATIONS.lock().unwrap();
    let generation = generations.entry(directory.to_path_buf()).or_default();
    *generation = generation.wrapping_add(1);
    let mut files = FILE_COMMIT_GENERATIONS.lock().unwrap();
    let generation = files.entry(path.to_path_buf()).or_default();
    *generation = generation.wrapping_add(1);
}
tokio::task_local! { static COLLECTION_INTENT: String; }
pub(crate) async fn collection_scope<T>(
    intent: String,
    future: impl std::future::Future<Output = T>,
) -> T {
    COLLECTION_INTENT.scope(intent, future).await
}
fn collection_tx_id() -> String {
    let fresh = tx_id();
    COLLECTION_INTENT
        .try_with(|intent| {
            if intent.is_empty() {
                fresh.clone()
            } else {
                format!("{intent}--{fresh}")
            }
        })
        .unwrap_or(fresh)
}

/// Startup replay must have settled WAL/projection before this is consulted.
/// Match the exact durable attempt, canonical bytes and provenance, including an
/// identical-content rewrite. Pre-existing rows or another writer are not proof.
pub(crate) fn collection_committed(root: &str, path: &Path, intent: &str) -> Result<bool> {
    if intent.is_empty() {
        return Ok(false);
    }
    let c = coordinate(root, path)?;
    let Some(owner) = probe_owner(root, &c)? else {
        return Ok(false);
    };
    // A parser-occupied view must surface as GenerationBusy after the bounded
    // retry; `is_committed` would swallow it into a false "not committed".
    let view = open_read_view_with_retry(&owner)?;
    if !committed_in_view(root, &c, &view)? {
        return Ok(false);
    }
    let mut last = None;
    if view.selection() == StoreSelection::New {
        let mut frames = frames::Frames::open(&wal_path(root, &c), &view)?;
        while let Some(frame) = frames.next()? {
            if let Record::Prepare { tx_id, new_sha, .. } = frame.record {
                last = Some((tx_id, new_sha));
            }
        }
        if !frames.complete {
            return Ok(false);
        }
    } else {
        let bytes = fs::read(wal_path(root, &c))?;
        let mut at = 0;
        while let Some((record, next)) = frame(&bytes, at) {
            if let Record::Prepare { tx_id, new_sha, .. } = record {
                last = Some((tx_id, new_sha));
            }
            at = next;
        }
    }
    let Some((tx, expected)) = last else {
        return Ok(false);
    };
    if !tx.starts_with(&format!("{intent}--")) || file_sha(path)?.as_deref() != Some(&expected) {
        return Ok(false);
    }
    anyhow::ensure!(readable(path), "recovery_conflict: isolated CSV");
    let mut source = crate::candle_authority::Rows::open(root, path, &expected)?;
    crate::candle_authority::verify_received(root, &c, &mut source, None)?;
    Ok(true)
}

pub fn tx_id() -> String {
    format!(
        "{}-{}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

pub use crate::backfill_util::create_parent;

#[cfg(test)]
thread_local! {
    pub(crate) static WAL_FSYNC_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn reset_wal_fsync_count() {
    WAL_FSYNC_COUNT.with(|count| count.set(0));
}
#[cfg(test)]
pub(crate) fn wal_fsync_count() -> usize {
    WAL_FSYNC_COUNT.with(|count| count.get())
}
fn count_wal_fsync() {
    #[cfg(test)]
    WAL_FSYNC_COUNT.with(|count| count.set(count.get() + 1));
}
fn sync_file(file: &fs::File) -> std::io::Result<()> {
    crate::backfill_util::fsync_file_counted(file, count_wal_fsync)
}
fn sync_parent(path: &Path) -> Result<()> {
    crate::backfill_util::sync_parent_counted(path, count_wal_fsync)
}

#[cfg(test)]
pub fn write_synced_with(path: &Path, body: &[u8], private: bool) -> Result<()> {
    create_parent(path)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(body)?;
    sync_file(&file)?;
    sync_parent(path)
}
fn directory(root: &str) -> PathBuf {
    Path::new(root).join("candle-ingestion/wal")
}
pub(crate) fn wal_path(root: &str, coordinate: &str) -> PathBuf {
    directory(root).join(format!("{}.wal", sha(coordinate.as_bytes())))
}
pub fn coordinate(root: &str, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root)?;
    if relative
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
        || !relative.starts_with("candle-store")
    {
        bail!("invalid WAL coordinate");
    }
    Ok(relative.to_string_lossy().into_owned())
}
fn canonical(root: &str, c: &str) -> Result<PathBuf> {
    let p = Path::new(root).join(c);
    coordinate(root, &p)?;
    Ok(p)
}
fn marker(path: &Path) -> PathBuf {
    path.with_extension("csv.recovery-conflict")
}
pub fn readable(path: &Path) -> bool {
    // Legacy exclusive reconciliation has no physical receipt to reopen.
    // Runtime consumers additionally validate the actual WAL/CSV image; when
    // WAL is absent, an existing physical receipt still cannot contradict CSV.
    check_commit_readable(path).is_ok()
}

/// `readable` for callers that already hold the root's `ExclusiveLease`.
/// `check_commit_readable` takes a shared read view, which always contends with
/// the caller's own exclusive admission (`GenerationBusy`); here the lease
/// itself proves the root is the legacy (non-`New`) store, and every other
/// owner/period-reset/projection check is kept. Fails closed on any error.
pub(crate) fn readable_under_exclusive(
    path: &Path,
    lease: &crate::series_ledger_store::ExclusiveLease,
) -> bool {
    let Some(root) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
        .and_then(Path::parent)
        .and_then(Path::to_str)
    else {
        return false;
    };
    let Ok(c) = coordinate(root, path) else {
        return false;
    };
    lease.check_root(Path::new(root)).is_ok() && read_owner(root, &c).is_ok()
}

/// Preserves `StoreError::GenerationBusy` instead of swallowing transient
/// parser contention into `recovery_conflict: coordinate isolated`.
fn check_commit_readable(path: &Path) -> Result<()> {
    if let Some(store) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
    {
        if let Some(root) = store.parent().and_then(Path::to_str) {
            let c = coordinate(root, path)?;
            let check = (|| -> Result<()> {
                let owner = read_owner(root, &c)?;
                if !wal_path(root, &c).try_exists()? {
                    if let Some(owner) = owner {
                        let view = open_read_view_with_retry(&owner)?;
                        if view.selection() == StoreSelection::New {
                            check_transaction_data_with_csv_sha_inner(
                                root, &c, &view, file_sha, true,
                            )?;
                        }
                    }
                }
                Ok(())
            })();
            if let Err(error) = check {
                if is_generation_busy(&error) {
                    return Err(error);
                }
                return Err(error.context("recovery_conflict: coordinate isolated"));
            }
        }
    }
    Ok(())
}

/// Post-recovery readability check for active physical-v2 commits. Reuses the
/// caller's `NewWritePermit` view instead of repeating `select` + `try_read_view`,
/// while keeping damage/isolation fail-closed and preserving `GenerationBusy`.
fn check_commit_readable_new(permit: &NewWritePermit, root: &str, c: &str) -> Result<()> {
    let check = (|| -> Result<()> {
        crate::candle_store::period_reset::check_ready(root, c)?;
        permit.handle().check_startup_write()?;
        // Sample activity before the pending flag: a commit that finishes in
        // between must not turn a transient state into recovery damage.
        let stamp = ReadStamp::sample(permit.handle(), c);
        if permit.handle().projection_pending(c) {
            if stamp.torn(permit.handle(), c) {
                return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                    "recovery_pending: {c}"
                ))));
            }
            bail!("recovery_pending: {c}");
        }
        if !wal_path(root, c).try_exists()? {
            check_transaction_data(root, c, permit.view())?;
        }
        Ok(())
    })();
    if let Err(error) = check {
        if is_generation_busy(&error) {
            return Err(error);
        }
        return Err(error.context("recovery_conflict: coordinate isolated"));
    }
    Ok(())
}

/// A marker or absent proof is not evidence of damage. Check the actual
/// transaction/CSV and the owner's confirmed recovery state instead.
pub(crate) fn check_readable(path: &Path) -> Result<()> {
    check_readable_with_csv_sha(path, file_sha)
}

fn check_readable_once_with_csv_sha(
    root: &str,
    c: &str,
    csv_sha: &mut impl FnMut(&Path) -> Result<Option<String>>,
) -> Result<()> {
    if let Some(owner) = read_owner(root, c)? {
        check_transaction_data_with_csv_sha_inner(
            root,
            c,
            &owner.try_read_view()?,
            csv_sha,
            false,
        )?;
    }
    Ok(())
}

/// Single quick readability attempt with no internal active-commit wait and
/// no internal bounded backoff. Callers with an outer retry budget use this so
/// waiting happens once (on the caller's completion signal / shutdown / limit)
/// instead of nesting the 2s inner wait inside every outer attempt.
pub(crate) fn check_readable_quick(path: &Path) -> Result<()> {
    if let Some(store) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
    {
        if let Some(root) = store.parent().and_then(Path::to_str) {
            let c = coordinate(root, path)?;
            let mut csv_sha = file_sha;
            check_readable_once_with_csv_sha(root, &c, &mut csv_sha)?;
        }
    }
    Ok(())
}

/// A reader with a verified CSV generation can supply its exact image hash.
/// WAL and ledger evidence are still read and checked against that image.
pub(crate) fn check_readable_with_csv_sha(
    path: &Path,
    mut csv_sha: impl FnMut(&Path) -> Result<Option<String>>,
) -> Result<()> {
    if let Some(store) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
    {
        if let Some(root) = store.parent().and_then(Path::to_str) {
            let c = coordinate(root, path)?;
            let wait_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut attempt = || check_readable_once_with_csv_sha(root, &c, &mut csv_sha);
            retry_transient_read_contention(|| {
                let result = attempt();
                let pending = result.as_ref().err().is_some_and(|error| {
                    error
                        .chain()
                        .any(|cause| cause.downcast_ref::<TransientRecoveryPending>().is_some())
                });
                if !pending {
                    return result;
                }
                // An in-process commit on this coordinate is running: wait for
                // its completion event and re-verify at once (no sleep, so a
                // following commit cannot slip into a polling gap). Anything
                // still transient goes through the single bounded backoff.
                if let Ok(owner) = StoreHandle::for_registered_root(Path::new(root)) {
                    loop {
                        if crate::candle_store::collection_gate::is_shutting_down(root) {
                            break;
                        }
                        let remaining =
                            wait_deadline.saturating_duration_since(std::time::Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        if owner.wait_active_commit_clear(
                            &c,
                            remaining.min(std::time::Duration::from_millis(10)),
                        ) {
                            break;
                        }
                    }
                }
                attempt()
            })?;
        }
    }
    Ok(())
}

/// Batch variant of `check_readable_with_csv_sha` that reuses a single
/// `(Arc<StoreHandle>, ReadView)` per root across coordinates and applies
/// short bounded retries (`[10, 20, 40]` ms) on `StoreError::GenerationBusy`.
pub(crate) fn check_readable_with_reusable_view(
    views: &mut HashMap<String, RootReadView>,
    path: &Path,
    csv_sha: Option<&str>,
) -> Result<()> {
    let Some(store) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
    else {
        return Ok(());
    };
    let Some(root) = store.parent().and_then(Path::to_str) else {
        return Ok(());
    };
    let c = coordinate(root, path)?;
    crate::candle_store::period_reset::check_ready(root, &c)?;
    if !views.contains_key(root) {
        match StoreHandle::for_registered_root(Path::new(root)) {
            Ok(owner) => {
                owner.check_startup_write()?;
                let view = retry_store_busy(true, || owner.try_read_view())?;
                views.insert(
                    root.to_owned(),
                    RootReadView::Registered {
                        owner,
                        view: Box::new(view),
                    },
                );
            }
            Err(e) if e.kind == ErrorKind::OwnerMismatch && e.detail == "root is not registered" => {
                views.insert(root.to_owned(), RootReadView::Unregistered);
            }
            Err(e) if e.is_not_found() && !wal_path(root, &c).try_exists()? => {
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }
    }
    let Some(RootReadView::Registered { owner, view }) = views.get(root) else {
        return Ok(());
    };
    owner.check_startup_write()?;
    // Sample activity before the pending flag: a commit that finishes in
    // between must not turn a transient state into recovery damage.
    let stamp = ReadStamp::sample(owner, &c);
    if owner.projection_pending(&c) {
        if stamp.torn(owner, &c) {
            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                "recovery_pending: {c}"
            ))));
        }
        bail!("recovery_pending: {c}");
    }
    let check = || {
        check_transaction_data_with_csv_sha_inner(
            root,
            &c,
            view,
            |_| Ok(csv_sha.map(str::to_owned)),
            true,
        )
    };
    let mut result = check();
    // One reused view serves a whole scan. Pages of finished coordinates stay
    // cached for speed, but are released once the budget is exhausted (one
    // retry) or half used, so a long scan cannot starve concurrent users.
    if result.as_ref().err().is_some_and(is_capacity_exceeded) {
        view.release_cached_metadata_pages()?;
        result = check();
    }
    if owner.metadata.remaining() < owner.caps.max_metadata_lock_pin_cache_bytes / 2 {
        let release = view.release_cached_metadata_pages();
        result?;
        return Ok(release?);
    }
    result
}

fn read_owner(root: &str, c: &str) -> Result<Option<std::sync::Arc<StoreHandle>>> {
    crate::candle_store::period_reset::check_ready(root, c)?;
    let owner = match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => owner,
        Err(e) if e.kind == ErrorKind::OwnerMismatch && e.detail == "root is not registered" => return Ok(None),
        Err(e) if e.is_not_found() && !wal_path(root, c).try_exists()? => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    owner.check_startup_write()?;
    // Sample activity before the pending flag: a commit that finishes in
    // between must not turn a transient state into recovery damage.
    let stamp = ReadStamp::sample(&owner, c);
    if owner.projection_pending(c) {
        if stamp.torn(&owner, c) {
            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                "recovery_pending: {c}"
            ))));
        }
        bail!("recovery_pending: {c}");
    }
    Ok(Some(owner))
}

/// Warm caches already own validated rows; confirmed recovery revokes their
/// use too, without rereading/hashing the historical CSV on every cache hit.
pub(crate) fn check_recovery_state(root: &str, c: &str) -> Result<()> {
    read_owner(root, c).map(|_| ())
}

/// Optional WAL/receipt absence permits ordinary received rows. An existing
/// unfinished or damaged transaction, or contradictory values, does not.
pub(crate) fn check_transaction_data(root: &str, c: &str, view: &ReadView) -> Result<()> {
    check_transaction_data_with_csv_sha_inner(root, c, view, file_sha, false)
}

fn check_transaction_data_with_csv_sha_inner(
    root: &str,
    c: &str,
    view: &ReadView,
    csv_sha: impl FnOnce(&Path) -> Result<Option<String>>,
    retry_busy: bool,
) -> Result<()> {
    // Sampled before any WAL/receipt read so a commit finishing mid-check is
    // still recognised as contention rather than damage.
    let stamp = ReadStamp::sample(view.handle(), c);
    let wal = wal_path(root, c);
    if !wal.try_exists()? {
        // Missing WAL is allowed. A present receipt still cannot contradict
        // the actual image or its own logical digest.
        if view.selection() == StoreSelection::New {
            if let Some(verified) = verified_coordinate_receipt(view, c, retry_busy)? {
                if let Some(receipt) = &verified.receipt {
                    if verified.receipt_binding
                        != crate::series_ledger_store::reader::ReceiptBinding::Bound
                    {
                        if stamp.torn(view.handle(), c) {
                            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                                "recovery_pending: commit during read for {c}"
                            ))));
                        }
                        bail!("recovery_conflict: ledger digest mismatch for {c}");
                    }
                    if csv_sha(&canonical(root, c)?)?.as_deref() != Some(receipt.new_sha.as_str()) {
                        if stamp.torn(view.handle(), c) {
                            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                                "recovery_pending: active projection in progress for {c}"
                            ))));
                        }
                        bail!("recovery_conflict: ledger/CSV checksum mismatch for {c}");
                    }
                }
            }
        }
        return Ok(());
    }
    let state = match cached_wal_transaction(&wal, view)? {
        startup::Decoded::Complete(state) => state,
        startup::Decoded::Missing => {
            if stamp.torn(view.handle(), c) {
                return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                    "recovery_pending: incomplete WAL for {c}"
                ))));
            }
            bail!("recovery_pending: incomplete WAL for {c}");
        }
        startup::Decoded::Conflict => {
            if stamp.torn(view.handle(), c) {
                return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                    "recovery_pending: commit during read for {c}"
                ))));
            }
            bail!("recovery_conflict: damaged WAL for {c}");
        }
    };
    let Some(Record::Prepare { coordinate: stored, tx_id, new_sha, old_sha, .. }) = &state.prepare else {
        return Ok(());
    };
    anyhow::ensure!(stored == c, "recovery_conflict: WAL coordinate mismatch for {c}");
    if !(state.replacement_aborted || (state.committed && state.applied && state.last_applied)) {
        if stamp.torn(view.handle(), c) {
            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                "recovery_pending: unapplied WAL for {c}"
            ))));
        }
        bail!("recovery_pending: unapplied WAL for {c}");
    }
    let expected = if state.replacement_aborted { old_sha.as_deref() } else { Some(new_sha.as_str()) };
    if csv_sha(&canonical(root, c)?)?.as_deref() != expected {
        if stamp.torn(view.handle(), c) {
            return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                "recovery_pending: active projection in progress for {c}"
            ))));
        }
        bail!("recovery_conflict: WAL/CSV checksum mismatch for {c}");
    }
    if !state.replacement_aborted && view.selection() == StoreSelection::New {
        if let Some(verified) = verified_coordinate_receipt(view, c, retry_busy)? {
            if let Some(receipt) = &verified.receipt {
                let epoch = &view.root().context("physical ledger root missing")?.ledger_epoch;
                let satisfied = verified.receipt_binding
                    == crate::series_ledger_store::reader::ReceiptBinding::Bound
                    && receipt.ledger_epoch == *epoch
                    && receipt.tx_id == *tx_id
                    && receipt.new_sha == *new_sha;
                if !satisfied {
                    if stamp.torn(view.handle(), c) {
                        return Err(anyhow::Error::new(TransientRecoveryPending(format!(
                            "recovery_pending: active projection in progress for {c}"
                        ))));
                    }
                    bail!("recovery_conflict: WAL/ledger values mismatch for {c}");
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
enum Record {
    Prepare {
        tx_id: String,
        coordinate: String,
        old_sha: Option<String>,
        new_sha: String,
        proof_ids: Vec<String>,
        temp_name: String,
        #[serde(default)]
        replace_image: bool,
    },
    Commit {
        tx_id: String,
    },
    Abort {
        tx_id: String,
    },
    Applied {
        tx_id: String,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct MigrationPlan {
    pub tx_id: String,
    pub coordinate: String,
    pub new_sha: String,
    pub rows: Vec<Row>,
    pub applied: bool,
    pub replace_image: bool,
    wal: PathBuf,
}

#[derive(Clone, Debug)]
pub(crate) enum MigrationRecovery {
    PreparedAbort { tx_id: String, coordinate: String },
    Committed(MigrationPlan),
}
fn append(path: &Path, record: &Record) -> Result<()> {
    #[cfg(test)]
    if matches!(record, Record::Commit { .. }) {
        let fault = COMMIT_FAULT.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot
                .as_ref()
                .is_some_and(|(root, _)| path.starts_with(root))
            {
                slot.take().map(|(_, error)| error)
            } else {
                None
            }
        });
        if let Some(error) = fault {
            return Err(error.into());
        }
    }
    create_parent(path)?;
    let payload = serde_json::to_vec(record)?;
    if payload.len() > MAX_FRAME {
        bail!("WAL frame exceeds cap");
    }
    let length = (payload.len() as u32).to_be_bytes();
    let mut hashed = length.to_vec();
    hashed.extend_from_slice(&payload);
    let checksum = hex::decode(sha(&hashed))?;
    let write_tail = |file: &mut fs::File| -> std::io::Result<()> {
        file.write_all(&length)?;
        file.write_all(&checksum)?;
        file.write_all(&payload)
    };
    match OpenOptions::new().append(true).open(path) {
        Ok(mut file) => {
            anyhow::ensure!(file.metadata()?.len() >= HEADER as u64, "WAL has no valid frame");
            file.write_all(MAGIC)?;
            write_tail(&mut file)?;
            sync_file(&mut file)?;
            // Appending to an existing WAL does not change directory entries;
            // file.sync_all persists the appended frame and inode size.
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            anyhow::ensure!(matches!(record, Record::Prepare { .. }), "WAL must begin with PREPARE");
            use crate::series_ledger_store::paths::{AtomicMode, Dir};
            let parent = std::path::absolute(path.parent().context("WAL parent missing")?)?;
            let name = path.file_name().and_then(|s| s.to_str()).context("invalid WAL name")?;
            // Create-only rename publishes one complete, synced frame. A crash
            // during the write can leave only an unpublished .tmp sibling.
            Dir::open_root(&parent)?.atomic_write_with(
                name,
                // SAFETY: geteuid takes no arguments and has no preconditions.
                unsafe { libc::geteuid() },
                AtomicMode::CreateOnly,
                false,
                HEADER + payload.len(),
                |file| {
                    file.write_all(MAGIC)?;
                    #[cfg(test)]
                    tests::first_prepare_checkpoint(path)?;
                    write_tail(file)
                },
            )?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}
fn frame(bytes: &[u8], at: usize) -> Option<(Record, usize)> {
    let header = bytes.get(at..at + HEADER)?;
    if &header[..4] != MAGIC {
        return None;
    }
    let len = u32::from_be_bytes(header[4..8].try_into().ok()?) as usize;
    if len > MAX_FRAME {
        return None;
    }
    let payload = bytes.get(at + HEADER..at + HEADER + len)?;
    let mut hashed = header[4..8].to_vec();
    hashed.extend_from_slice(payload);
    if hex::encode(&header[8..40]) != sha(&hashed) {
        return None;
    }
    Some((serde_json::from_slice(payload).ok()?, at + HEADER + len))
}
fn records(path: &Path, _permit: &LegacyWritePermit) -> Result<Vec<Record>> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let (out, valid) = decode_records(&bytes)?;
    // Without a valid frame, a torn old first write and a truncated committed
    // journal can have identical bytes. Keep the evidence and fail closed.
    anyhow::ensure!(valid > 0, "WAL has no valid frame");
    if valid != bytes.len() {
        let file = OpenOptions::new().write(true).open(path)?;
        file.set_len(valid as u64)?;
        sync_file(&file)?;
        sync_parent(path)?;
    }
    Ok(out)
}
fn decode_records(bytes: &[u8]) -> Result<(Vec<Record>, usize)> {
    let mut at = 0;
    let mut out = vec![];
    while at < bytes.len() {
        if let Some((record, next)) = frame(bytes, at) {
            out.push(record);
            at = next;
            continue;
        }
        if (at + 1..bytes.len()).any(|i| bytes[i..].starts_with(MAGIC) && frame(bytes, i).is_some())
        {
            bail!("middle WAL checksum/framing corruption");
        }
        if let Some(h) = bytes.get(at..at + HEADER) {
            let len = u32::from_be_bytes(h[4..8].try_into().unwrap()) as usize;
            if &h[..4] == MAGIC && len <= MAX_FRAME {
                if let Some(payload) = bytes.get(at + HEADER..at + HEADER + len) {
                    let mut hashed = h[4..8].to_vec();
                    hashed.extend_from_slice(payload);
                    if hex::encode(&h[8..40]) == sha(&hashed) {
                        bail!("checksum-valid malformed WAL record");
                    }
                }
            }
        }
        // A fully delimited bad record followed by bytes is also middle damage,
        // even if the following record itself was torn during the crash.
        if let Some(h) = bytes.get(at..at + HEADER) {
            if &h[..4] == MAGIC {
                let len = u32::from_be_bytes(h[4..8].try_into().unwrap()) as usize;
                if len <= MAX_FRAME && at + HEADER + len < bytes.len() {
                    bail!("middle WAL corruption before torn tail");
                }
            }
        }
        break;
    }
    Ok((out, at))
}

/// Read-only migration planning. It never truncates a torn tail, appends a
/// terminal record, creates an isolation marker, or removes a prepared CSV.
/// Each committed canonical image is validated before it reaches the callback.
pub(crate) fn for_each_migration_recovery(
    root: &str,
    max_total_wal_bytes: u64,
    max_coordinates: usize,
    mut callback: impl FnMut(MigrationRecovery) -> Result<()>,
) -> Result<()> {
    crate::candle_store::period_reset::require_settled(root)?;
    let entries = match fs::read_dir(directory(root)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|value| value.to_str()) == Some("wal") {
            paths.push(path);
            if paths.len() > max_coordinates {
                bail!("migration WAL coordinate cap exceeded");
            }
        }
    }
    paths.sort();
    let mut total = 0u64;
    for path in paths {
        let metadata = fs::metadata(&path)?;
        total = total
            .checked_add(metadata.len())
            .context("migration WAL bytes overflow")?;
        if total > max_total_wal_bytes {
            bail!("migration WAL byte cap exceeded");
        }
        let bytes = fs::read(&path)?;
        let (records, valid) = decode_records(&bytes)?;
        if valid != bytes.len() {
            bail!("migration refuses torn WAL tail");
        }
        let descriptor = fs::read_to_string(path.with_extension("coordinate"))?;
        if path != wal_path(root, &descriptor) {
            bail!("migration WAL descriptor/path mismatch");
        }
        let mut pending: Option<(String, String, String, Vec<String>, bool)> = None;
        let mut committed = false;
        let mut applied = false;
        for record in records {
            match record {
                Record::Prepare {
                    tx_id,
                    coordinate,
                    new_sha,
                    proof_ids,
                    replace_image,
                    ..
                } => {
                    if pending.is_some() && !committed {
                        bail!("PREPARE without preceding terminal record");
                    }
                    pending = Some((tx_id, coordinate, new_sha, proof_ids, replace_image));
                    committed = false;
                    applied = false;
                }
                Record::Commit { tx_id } => {
                    let Some((expected, _, _, _, _)) = &pending else {
                        bail!("orphan COMMIT");
                    };
                    if &tx_id != expected {
                        bail!("WAL tx mismatch");
                    }
                    committed = true;
                }
                Record::Applied { tx_id } => {
                    let Some((expected, _, _, _, _)) = &pending else {
                        bail!("orphan APPLIED");
                    };
                    if &tx_id != expected || !committed {
                        bail!("APPLIED before matching COMMIT");
                    }
                    applied = true;
                }
                Record::Abort { tx_id } => {
                    let Some((expected, _, _, _, _)) = &pending else {
                        bail!("orphan ABORT");
                    };
                    if &tx_id != expected || committed {
                        bail!("invalid ABORT terminal");
                    }
                    pending = None;
                    committed = false;
                    applied = false;
                }
            }
        }
        let Some((tx_id, coordinate, new_sha, proof_ids, replace_image)) = pending else {
            continue;
        };
        if coordinate != descriptor {
            bail!("migration WAL coordinate mismatch");
        }
        if !committed {
            callback(MigrationRecovery::PreparedAbort { tx_id, coordinate })?;
            continue;
        }
        let canonical_path = canonical(root, &coordinate)?;
        crate::candle_store::period_reset::check_ready(root, &coordinate)?;
        let canonical_bytes = fs::read(&canonical_path)?;
        if sha(&canonical_bytes) != new_sha {
            bail!("migration committed canonical SHA mismatch");
        }
        let rows = std::str::from_utf8(&canonical_bytes)?
            .lines()
            .map(Row::parse)
            .collect::<Result<Vec<_>>>()?;
        let actual = rows
            .iter()
            .filter(|row| !row.proof_id.is_empty())
            .map(|row| row.proof_id.clone())
            .collect::<BTreeSet<_>>();
        if actual != proof_ids.into_iter().collect() {
            bail!("migration committed proof set mismatch");
        }
        crate::candle_provenance::verify(root, &coordinate, &rows)?;
        callback(MigrationRecovery::Committed(MigrationPlan {
            tx_id,
            coordinate,
            new_sha,
            rows,
            applied,
            replace_image,
            wal: path,
        }))?;
    }
    Ok(())
}

pub(crate) fn migration_has_prepared_abort(root: &str) -> Result<bool> {
    let mut found = false;
    for_each_migration_recovery(root, 1_073_741_824, 100_000, |item| {
        if let MigrationRecovery::PreparedAbort { .. } = item {
            found = true;
        }
        Ok(())
    })?;
    Ok(found)
}

/// ACTIVE is already durable when this runs. Only the settled receipt and
/// APPLIED terminal are permitted; PreparedAbort remains unsupported and intact.
pub(crate) fn terminalize_migration(root: &str, owner: &StoreHandle) -> Result<()> {
    for_each_migration_recovery(
        root,
        owner.caps.max_input_bytes as u64,
        owner.caps.max_series,
        |item| match item {
            MigrationRecovery::PreparedAbort { tx_id, coordinate } => {
                bail!("unsupported_prepared_abort:{tx_id}:{coordinate}")
            }
            MigrationRecovery::Committed(plan) => {
                let (active, envelope) =
                    crate::series_ledger_store::reader::coordinate_under_exclusive(
                        owner,
                        &plan.coordinate,
                    )?;
                let status = crate::series_ledger_store::reader::validate_wal_projection(
                    &envelope,
                    &active.ledger_epoch,
                    &crate::series_ledger_store::WalProjection {
                        tx_id: &plan.tx_id,
                        new_sha: &plan.new_sha,
                        canonical_and_evidence_valid: true,
                        storage_available: true,
                    },
                )?;
                if status != ProjectionCheck::Satisfied {
                    bail!("active migration receipt is not bound: {status:?}");
                }
                let settled = directory(root).join(format!("{}.settled.json", plan.tx_id));
                crate::candle_provenance::immutable(
                    &settled,
                    &serde_json::to_string(&serde_json::json!({
                        "tx_id":plan.tx_id,
                        "coordinate":plan.coordinate,
                        "rows_written":plan.rows.len()
                    }))?,
                )?;
                if !plan.applied {
                    append(&plan.wal, &Record::Applied { tx_id: plan.tx_id })?;
                }
                Ok(())
            }
        },
    )
}
fn file_sha(path: &Path) -> Result<Option<String>> {
    let _measurement = crate::boot_recovery_metrics::Validation::start();
    match crate::candle_authority::hash_file(path, crate::boot_recovery_metrics::Source::Csv) {
        Ok(hash) => Ok(Some(hash)),
        Err(error) if crate::candle_authority::is_not_found(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn commit<'a>(
    permit: &LegacyWritePermit,
    root: &str,
    path: &Path,
    rows: impl Into<WriteInput<'a, Row>>,
) -> Result<usize> {
    commit_steps(permit, root, path, rows, |_| Ok(()))
}

/// Commit a canonical CSV image while a physical-v2 ledger is active. The
/// generation permit is acquired before the caller's CSV lock and remains held
/// through the projection receipt and APPLIED terminal, preserving the same
/// commit point and WAL ordering as the legacy writer.
pub fn commit_new<'a>(
    permit: &NewWritePermit, root: &str, path: &Path,
    rows: impl Into<WriteInput<'a, Row>>,
) -> Result<usize> {
    let input = rows.into();
    input.admit()?;
    let c = coordinate(root, path)?;
    permit.check_coordinate(Path::new(root), &c)?;
    let ready = ensure_new_wal_ready_with_previous(permit, root, &c)?;
    commit_new_after_recovery(permit, root, path, input, ready.previous_applied_tx)
}

// Both callers settle the existing transaction while owning the CSV lock,
// before reading/merging its rows. Keep final admission checks at publication.
fn commit_new_after_recovery<'a>(
    permit: &NewWritePermit,
    root: &str,
    path: &Path,
    rows: impl Into<WriteInput<'a, Row>>,
    previous_applied_tx: Option<String>,
) -> Result<usize> {
    commit_new_after_recovery_prepared(
        permit,
        root,
        path,
        rows,
        None,
        None,
        previous_applied_tx,
        None,
    )
}

fn encode_rows(rows: &[Row]) -> String {
    let mut body = String::with_capacity(rows.len() * 192);
    for row in rows {
        let c = row.candle;
        write!(
            body,
            "{},{},{},{},{},{},{},{},{},{}\n",
            c.ts,
            c.open,
            c.high,
            c.low,
            c.close,
            c.volume,
            row.source,
            row.price_basis,
            row.proof_id,
            row.row_hash
        )
        .expect("String formatting cannot fail");
    }
    body
}

fn same_staged_row(input: &Row, row: &Row) -> bool {
    input.candle.ts == row.candle.ts
        && input.candle.open.to_bits() == row.candle.open.to_bits()
        && input.candle.high.to_bits() == row.candle.high.to_bits()
        && input.candle.low.to_bits() == row.candle.low.to_bits()
        && input.candle.close.to_bits() == row.candle.close.to_bits()
        && input.candle.volume.to_bits() == row.candle.volume.to_bits()
        && input.source == row.source
        && input.price_basis == row.price_basis
        && input.proof_id == row.proof_id
        && input.row_hash == row.row_hash
}

fn verify_staged_csv_rows(
    checked: &mut crate::candle_authority::Rows<'_>,
    rows: &[Row],
) -> Result<()> {
    let checked_rows = checked.visit(|row, i| {
        anyhow::ensure!(
            rows.get(i)
                .is_some_and(|input| same_staged_row(input, row)),
            "staged row differs from input"
        );
        Ok(())
    })?;
    anyhow::ensure!(checked_rows == rows.len(), "staged row count mismatch");
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct CommitPhaseTimings {
    prestage_ms: u64,
    projection_ms: u64,
    settle_ms: u64,
}

fn commit_new_after_recovery_prepared<'a>(
    permit: &NewWritePermit,
    root: &str,
    path: &Path,
    rows: impl Into<WriteInput<'a, Row>>,
    precomputed_old_sha: Option<Option<String>>,
    preverified: Option<&BTreeMap<i64, Row>>,
    previous_applied_tx: Option<String>,
    mut timings: Option<&mut CommitPhaseTimings>,
) -> Result<usize> {
    let phase_started = Instant::now();
    // Must precede even the immutable coordinate descriptor, not only CSV temp.
    let input = rows.into();
    let rows = input.admit()?;
    // Both callers (`commit_new`, `merge_runtime`) already verified
    // `permit.check_coordinate` and `ensure_new_wal_ready`, and
    // `with_projection_input` verifies `permit.check_coordinate` again right
    // before publication. Avoid an extra redundant `select` / `h.parse` lock.
    let c = coordinate(root, path)?;
    tag_pre_commit_busy(check_commit_readable_new(permit, root, &c))?;
    if let Some(preverified) = preverified {
        let reverify: Vec<Row> = rows
            .iter()
            .filter(|row| preverified.get(&row.candle.ts) != Some(*row))
            .cloned()
            .collect();
        if !reverify.is_empty() {
            crate::candle_authority::verify_received(
                root,
                &c,
                &mut crate::candle_authority::Rows::Slice(&reverify),
                None,
            )?;
        }
    } else {
        crate::candle_authority::verify_received(
            root,
            &c,
            &mut crate::candle_authority::Rows::Slice(rows),
            None,
        )?;
    }
    let gate = crate::us_ticker_identity::CoordinateGate::prepare(root, &c)?;
    anyhow::ensure!(
        !gate.any_excluded(rows.iter().map(|r| &r.candle))?,
        "ticker_identity_boundary: direct commit contains excluded rows"
    );
    let tx = collection_tx_id();
    let temp_name = format!("{}.{}.tmp", path.file_name().unwrap().to_string_lossy(), tx);
    let tmp = path.with_file_name(&temp_name);
    let body = encode_rows(rows);
    let new_sha = { let _measurement=crate::boot_recovery_metrics::Validation::start(); sha(body.as_bytes()) };
    let wal = wal_path(root, &c);
    let mut committed = false;
    let mut wal_started = false;
    let _projection_timer = crate::us_candle_store::update_metrics::timer(
        crate::us_candle_store::update_metrics::Phase::CalendarProjection,
    );
    struct PreStaged {
        old_sha: Option<String>,
        proof_ids: Vec<String>,
    }
    struct StagedTempGuard {
        path: PathBuf,
        keep: bool,
    }
    impl Drop for StagedTempGuard {
        fn drop(&mut self) {
            if !self.keep {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
    let mut staged_guard: Option<StagedTempGuard> = None;
    // Stage the new CSV outside begin_active_commit and the hot projection
    // slot: the caller still holds the per-CSV file lock, and the Drop guard
    // removes the unpublished temp unless PREPARE becomes durable. Only an
    // already existing parent directory is pre-staged so a rejected new
    // coordinate never leaves an empty directory behind.
    let prestaged = if path.parent().is_some_and(Path::exists) {
        let pre = (|| -> Result<PreStaged> {
            let mut staged = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            staged_guard = Some(StagedTempGuard {
                path: tmp.clone(),
                keep: false,
            });
            staged.write_all(body.as_bytes())?;
            let mut checked = crate::candle_authority::Rows::open(root, &tmp, &new_sha)?;
            verify_staged_csv_rows(&mut checked, rows)?;
            crate::candle_integrity::validate_rows_or_quarantine(root, &c, rows)?;
            anyhow::ensure!(
                checked.actual_sha() == Some(new_sha.as_str()),
                "temporary CSV hash mismatch"
            );
            sync_file(&staged)?;
            drop(staged);
            sync_parent(&tmp)?;
            let old_sha = match &precomputed_old_sha {
                Some(old_sha) => old_sha.clone(),
                None => file_sha(path)?,
            };
            let proof_ids = rows
                .iter()
                .filter(|row| !row.proof_id.is_empty())
                .map(|row| row.proof_id.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            Ok(PreStaged { old_sha, proof_ids })
        })();
        match pre {
            Ok(pre) => {
                #[cfg(test)]
                STAGE2_PRE_STAGE_HOOK.with(|hook| {
                    if let Some(hook) = hook.borrow_mut().take() {
                        hook(&tmp);
                    }
                });
                Some(pre)
            }
            Err(error) => {
                return Err(error.context(format!(
                    "projection failed for {c}, tx {tx}, committed={committed}"
                )));
            }
        }
    } else {
        None
    };
    let prestage_ms = phase_started.elapsed().as_millis() as u64;
    let projection_started = Instant::now();
    let active_commit = permit.handle().begin_active_commit(&c);
    let result = crate::series_ledger_store::writer::with_wal_image_projection(
        input.replace_image,
        root,
        &c,
        rows,
        None,
        &tx,
        &new_sha,
        permit,
        None,
        || {
            let _storage_timer = crate::us_candle_store::update_metrics::timer(
                crate::us_candle_store::update_metrics::Phase::WalCsv,
            );
            wal_started = true;
            crate::candle_provenance::immutable(&wal.with_extension("coordinate"), &c)?;
            let (old_sha, proof_ids) = if let Some(pre) = prestaged {
                (pre.old_sha, pre.proof_ids)
            } else {
                create_parent(&tmp)?;
                let mut staged = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
                staged_guard = Some(StagedTempGuard {
                    path: tmp.clone(),
                    keep: false,
                });
                staged.write_all(body.as_bytes())?;
                let mut checked = crate::candle_authority::Rows::open(root, &tmp, &new_sha)?;
                verify_staged_csv_rows(&mut checked, rows)?;
                crate::candle_integrity::validate_rows_or_quarantine(root, &c, rows)?;
                anyhow::ensure!(
                    checked.actual_sha() == Some(new_sha.as_str()),
                    "temporary CSV hash mismatch"
                );
                sync_file(&staged)?;
                drop(staged);
                sync_parent(&tmp)?;
                let old_sha = match &precomputed_old_sha {
                    Some(old_sha) => old_sha.clone(),
                    None => file_sha(path)?,
                };
                let proof_ids = rows
                    .iter()
                    .filter(|row| !row.proof_id.is_empty())
                    .map(|row| row.proof_id.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                (old_sha, proof_ids)
            };
            permit.handle().check_startup_write()?;
            append(
                &wal,
                &Record::Prepare {
                    tx_id: tx.clone(),
                    coordinate: c.clone(),
                    old_sha,
                    new_sha: new_sha.clone(),
                    proof_ids,
                    temp_name,
                    replace_image: input.replace_image,
                },
            )?;
            // PREPARE is durable: recovery now owns the temp file until the
            // publish commits or aborts.
            if let Some(guard) = staged_guard.as_mut() {
                guard.keep = true;
            }
            permit
                .handle()
                .set_projection_pending(&c, Some("projection_incomplete"));
            permit.handle().check_startup_write()?;
            #[cfg(test)]
            identity_cleanup::before_rename()?;
            fs::rename(&tmp, path)?;
            publish_commit(path);
            sync_parent(path)?;
            append(&wal, &Record::Commit { tx_id: tx.clone() })?;
            #[cfg(test)]
            after_commit_fault(&wal)?;
            committed = true;
            Ok(())
        },
    );
    let commit = result.map_err(|error| {
        tracing::warn!(coordinate=%c, tx_id=%tx, committed,
            error_class=?error.downcast_ref::<crate::series_ledger_store::StoreError>().map(|e| e.kind),
            error=%bounded_error_chain(&error),
            "WAL projection failed; committed transactions require limited redo");
        // Only typed ledger date evidence before the callback can authorize
        // isolation. A matching diagnostic or committed=false is insufficient.
        let error = if let Some(preflight) = calendar_projection_preflight(&error, wal_started) {
            error.context(preflight)
        } else if !wal_started && !committed && is_generation_busy(&error) {
            let msg = error.to_string();
            error.context(PreCommitGenerationBusy(msg))
        } else {
            error
        };
        error.context(format!("projection failed for {c}, tx {tx}, committed={committed}"))
    })?;
    let projection_ms = projection_started.elapsed().as_millis() as u64;
    let settle_started = Instant::now();
    crate::candle_provenance::immutable(
        &directory(root).join(format!("{tx}.settled.json")),
        &serde_json::to_string(
            &serde_json::json!({"tx_id":tx,"coordinate":c,"rows_written":rows.len()}),
        )?,
    )?;
    append(&wal, &Record::Applied { tx_id: tx.clone() })?;
    if let Some(meta) = &commit.verified_receipt {
        seed_verified_coordinate_receipt(permit.handle(), &c, &commit.epoch, meta);
    }
    permit.handle().set_projection_pending(&c, None);
    drop(active_commit);
    if let Some(previous) = previous_applied_tx.as_deref() {
        if previous != tx
            && crate::series_ledger_store::paths::components(previous)
                .is_ok_and(|parts| parts.len() == 1)
        {
            let _ = fs::remove_file(
                directory(root).join(format!("{previous}.settled.json")),
            );
        }
    }
    if commit.metrics.new_coordinate {
        // The transaction is already durable. Report cleanup failure without
        // reporting a failed commit or reopening the coordinate's pending gate.
        match crate::series_ledger_store::writer::cleanup_settled_publication(
            root,
            &c,
            &tx,
            permit,
            Some(&commit),
        ) {
            Ok(true) => {}
            status => tracing::warn!(coordinate=%c, tx_id=%tx, ?status, "settled publication cleanup incomplete"),
        }
    }
    let settle_ms = settle_started.elapsed().as_millis() as u64;
    if let Some(slot) = timings.as_mut() {
        slot.prestage_ms = prestage_ms;
        slot.projection_ms = projection_ms;
        slot.settle_ms = settle_ms;
    }
    Ok(rows.len())
}

pub(crate) fn publication_applied(
    root: &str,
    coordinate: &str,
    tx: &str,
    new_sha: &str,
    view: &ReadView,
) -> Result<bool> {
    let startup::Decoded::Complete(state) =
        startup::transaction(&wal_path(root, coordinate), view)?
    else {
        return Ok(false);
    };
    Ok(state.applied
        && state.last_applied
        && matches!(
            state.prepare,
            Some(Record::Prepare { tx_id, coordinate: c, new_sha: sha, .. })
                if tx_id == tx && c == coordinate && sha == new_sha
        ))
}

pub(crate) fn publication_not_prepared(
    root: &str,
    coordinate: &str,
    tx: &str,
    view: &ReadView,
) -> Result<bool> {
    let mut frames = match frames::Frames::open(&wal_path(root, coordinate), view) {
        Ok(frames) => frames,
        Err(error) if crate::candle_authority::is_not_found(&error) => return Ok(true),
        Err(error) => return Err(error),
    };
    while let Some(frame) = frames.next()? {
        let id = match frame.record {
            Record::Prepare { tx_id, .. }
            | Record::Commit { tx_id }
            | Record::Applied { tx_id }
            | Record::Abort { tx_id } => tx_id,
        };
        if id == tx {
            return Ok(false);
        }
    }
    Ok(frames.complete)
}

struct DeferredWalCheck {
    new_sha: String,
    proof_ids: Vec<String>,
}
#[derive(Default)]
struct NewWalReady {
    deferred: Option<DeferredWalCheck>,
    previous_applied_tx: Option<String>,
}

fn ensure_new_wal_ready(
    permit: &NewWritePermit,
    root: &str,
    coordinate: &str,
) -> Result<()> {
    ensure_new_wal_ready_inner(permit, root, coordinate, false).map(|_| ())
}

fn ensure_new_wal_ready_with_previous(
    permit: &NewWritePermit,
    root: &str,
    coordinate: &str,
) -> Result<NewWalReady> {
    ensure_new_wal_ready_inner(permit, root, coordinate, false)
}

/// `merge_runtime` reads and verifies the canonical CSV immediately under the
/// same CSV lock before any mutation. Defer only the applied-canonical
/// read/hash/proof pass to that single `merged_rows_inner` verification so it
/// is not repeated three times; non-applied recovery still verifies here.
fn ensure_new_wal_ready_for_merge(
    permit: &NewWritePermit,
    root: &str,
    coordinate: &str,
) -> Result<NewWalReady> {
    ensure_new_wal_ready_inner(permit, root, coordinate, true)
}

fn ensure_new_wal_ready_inner(
    permit: &NewWritePermit,
    root: &str,
    coordinate: &str,
    defer_applied: bool,
) -> Result<NewWalReady> {
    let wal = wal_path(root, coordinate);
    crate::candle_store::period_reset::check_ready(root, coordinate)?;
    if !wal.try_exists()? && !permit.handle().projection_pending(coordinate) {
        let current = current_recovery_view(permit)?;
        check_transaction_data(root, coordinate, current.as_ref().unwrap_or(permit.view()))?;
        return Ok(NewWalReady::default());
    }
    let mut deferred = None;
    let mut previous_applied_tx = None;
    let projection = recover_new_coordinate_inner(
        root,
        coordinate,
        permit,
        &wal,
        false,
        if defer_applied {
            Some(&mut deferred)
        } else {
            None
        },
        Some(&mut previous_applied_tx),
    )?;
    match projection {
        ProjectionCheck::Satisfied => Ok(NewWalReady {
            deferred,
            previous_applied_tx,
        }),
        status => bail!(
            "physical-v2 projection pending for {coordinate}: {status:?}; new PREPARE refused"
        ),
    }
}
fn commit_steps<'a>(
    permit: &LegacyWritePermit,
    root: &str,
    path: &Path,
    rows: impl Into<WriteInput<'a, Row>>,
    mut checkpoint: impl FnMut(u8) -> Result<()>,
) -> Result<usize> {
    let storage_timer = crate::us_candle_store::update_metrics::timer(
        crate::us_candle_store::update_metrics::Phase::WalCsv,
    );
    // Independent final check before checkpoint 1 and the first filesystem write.
    let input = rows.into();
    let rows = input.admit()?;
    tag_pre_commit_busy(
        permit
            .check_coordinate(Path::new(root), &coordinate(root, path)?)
            .map_err(Into::into),
    )?;
    crate::candle_store::period_reset::check_ready(root, &coordinate(root, path)?)?;
    tag_pre_commit_busy(check_commit_readable(path))?;
    let c = coordinate(root, path)?;
    crate::candle_authority::verify_received(root, &c, &mut crate::candle_authority::Rows::Slice(rows), None)?;
    let gate = crate::us_ticker_identity::CoordinateGate::prepare(root, &c)?;
    anyhow::ensure!(
        !gate.any_excluded(rows.iter().map(|r| &r.candle))?,
        "ticker_identity_boundary: direct commit contains excluded rows"
    );
    checkpoint(1)?;
    let tx = collection_tx_id();
    let temp_name = format!("{}.{}.tmp", path.file_name().unwrap().to_string_lossy(), tx);
    let tmp = path.with_file_name(&temp_name);
    let body = encode_rows(rows);
    create_parent(&tmp)?;
    let mut staged = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    staged.write_all(body.as_bytes())?;
    let checked = crate::candle_csv::read(&tmp)?;
    crate::candle_authority::verify_received(root, &c, &mut crate::candle_authority::Rows::Slice(&checked), None)?;
    crate::candle_integrity::validate_or_quarantine(
        root,
        &c,
        "csv_v2",
        &checked.iter().map(|r| r.candle).collect::<Vec<_>>(),
    )?;
    if file_sha(&tmp)?.as_deref() != Some(sha(body.as_bytes()).as_str()) {
        bail!("temporary CSV hash mismatch");
    }
    sync_file(&staged)?;
    sync_parent(&tmp)?;
    checkpoint(2)?;
    let old_sha = file_sha(path)?;
    let new_sha = sha(body.as_bytes());
    let proof_ids = rows
        .iter()
        .filter(|r| !r.proof_id.is_empty())
        .map(|r| r.proof_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let wal = wal_path(root, &c);
    append(
        &wal,
        &Record::Prepare {
            tx_id: tx.clone(),
            coordinate: c.clone(),
            old_sha,
            new_sha,
            proof_ids,
            temp_name,
            replace_image: input.replace_image,
        },
    )?;
    checkpoint(3)?;
    #[cfg(test)]
    identity_cleanup::before_rename()?;
    fs::rename(&tmp, path)?;
    // Rename is the canonical commit point. Publish it before any evaluation
    // may reuse a history snapshot taken against the preceding generation.
    publish_commit(path);
    sync_parent(path)?;
    checkpoint(4)?;
    append(&wal, &Record::Commit { tx_id: tx.clone() })?;
    checkpoint(5)?;
    drop(storage_timer);
    let _projection_timer = crate::us_candle_store::update_metrics::timer(
        crate::us_candle_store::update_metrics::Phase::CalendarProjection,
    );
    crate::data_integrity_ledger::apply_wal_image(
        root,
        &c,
        rows,
        None,
        permit,
        input.replace_image,
    )?;
    crate::candle_provenance::immutable(
        &directory(root).join(format!("{tx}.settled.json")),
        &serde_json::to_string(
            &serde_json::json!({"tx_id":tx,"coordinate":c,"rows_written":rows.len()}),
        )?,
    )?;
    checkpoint(6)?;
    append(&wal, &Record::Applied { tx_id: tx })?;
    permit.clear_projection_pending(&c);
    Ok(rows.len())
}

fn isolate(root: &str, c: &str, error: &anyhow::Error, permit: &LegacyWritePermit) -> Result<()> {
    permit.check_coordinate(Path::new(root), c)?;
    let path = canonical(root, c)?;
    let owner = StoreHandle::for_registered_root(Path::new(root))?;
    if check_transaction_data(root, c, &owner.try_read_view()?).is_err() {
        owner.set_projection_pending(c, Some("recovery_conflict"));
    }
    crate::backfill_util::write_atomic(
        &marker(&path),
        &serde_json::to_string(
            &serde_json::json!({"coordinate":c,"error_class":"recovery_conflict","severity":"critical","reason":error.to_string()}),
        )?,
    )?;
    crate::data_integrity_ledger::apply_wal_rows(root, c, &[], Some("recovery_conflict"), permit)?;
    tracing::error!(
        coordinate = c,
        severity = "critical",
        "recovery_conflict: {error:#}"
    );
    Ok(())
}

pub fn recover_coordinate(permit: &LegacyWritePermit, root: &str, path: &Path) -> Result<()> {
    crate::candle_store::period_reset::check_ready(root, &coordinate(root, path)?)?;
    permit.check_coordinate(Path::new(root), &coordinate(root, path)?)?;
    let c = coordinate(root, path)?;
    if let Err(error) = recover_file(root, &wal_path(root, &c), &c, permit) {
        if is_storage_error(&error) {
            return Err(error);
        }
        isolate(root, &c, &error, permit)?;
        return Err(error.context("recovery_conflict"));
    }
    permit.clear_projection_pending(&c);
    Ok(())
}
fn recover_file(root: &str, wal: &Path, c: &str, permit: &LegacyWritePermit) -> Result<()> {
    crate::candle_store::period_reset::check_ready(root, c)?;
    permit.check_coordinate(Path::new(root), c)?;
    let entries = records(wal, permit)?;
    let mut pending = None;
    let mut committed = false;
    let mut applied = false;
    for record in entries {
        match record {
            p @ Record::Prepare { .. } => {
                if pending.is_some() && !committed {
                    bail!("PREPARE without preceding terminal record");
                }
                pending = Some(p);
                committed = false;
                applied = false;
            }
            Record::Commit { ref tx_id }
            | Record::Applied { ref tx_id }
            | Record::Abort { ref tx_id } => {
                let Some(Record::Prepare {
                    tx_id: expected, ..
                }) = &pending
                else {
                    bail!("orphan WAL terminal record");
                };
                if expected != tx_id {
                    bail!("WAL tx_id mismatch");
                }
                match record {
                    Record::Commit { .. } => committed = true,
                    Record::Applied { .. } => {
                        if !committed {
                            bail!("APPLIED before COMMIT");
                        }
                        applied = true;
                    }
                    Record::Abort { .. } => {
                        pending = None;
                        committed = false;
                        applied = false;
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
    let Some(Record::Prepare {
        tx_id,
        coordinate: stored,
        old_sha,
        new_sha,
        proof_ids,
        temp_name,
        replace_image,
    }) = pending
    else {
        return Ok(());
    };
    if stored != c {
        bail!("WAL coordinate mismatch");
    }
    let path = canonical(root, c)?;
    let current_bytes = match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let current = current_bytes.as_deref().map(sha);
    if current.as_deref() == Some(new_sha.as_str()) {
        let rows = String::from_utf8(current_bytes.unwrap())?
            .lines()
            .map(Row::parse)
            .collect::<Result<Vec<_>>>()?;
        let actual = rows
            .iter()
            .filter(|r| !r.proof_id.is_empty())
            .map(|r| r.proof_id.clone())
            .collect::<BTreeSet<_>>();
        if actual != proof_ids.into_iter().collect() {
            bail!("WAL proof_ids mismatch");
        }
        if applied {
            crate::candle_authority::verify_received(root, c, &mut crate::candle_authority::Rows::Slice(&rows), None)?;
        } else {
            crate::candle_provenance::verify(root, c, &rows)?;
        }
        if !committed {
            append(
                wal,
                &Record::Commit {
                    tx_id: tx_id.clone(),
                },
            )?;
        }
        if !applied {
            crate::data_integrity_ledger::apply_wal_image(
                root,
                c,
                &rows,
                None,
                permit,
                replace_image,
            )?;
            append(wal, &Record::Applied { tx_id })?;
        }
    } else if current == old_sha && !committed {
        // The temporary image must still agree with PREPARE; missing or altered
        // evidence is a conflict, not permission to reclassify a committed row.
        let tmp = path.with_file_name(&temp_name);
        if !temp_name.starts_with(&format!("{}.", path.file_name().unwrap().to_string_lossy()))
            || temp_name.contains('/')
        {
            bail!("invalid WAL temp name");
        }
        if file_sha(&tmp)?.as_deref() != Some(new_sha.as_str()) {
            bail!("prepared CSV missing/hash mismatch");
        }
        crate::candle_provenance::verify(root, c, &crate::candle_csv::read(&tmp)?)?;
        if !replace_image {
            crate::data_integrity_ledger::apply_wal_rows(
                root,
                c,
                &fs::read_to_string(&path)?.lines().map(Row::parse).collect::<Result<Vec<_>>>()?,
                Some("wal_aborted_retry"),
                permit,
            )?;
        }
        append(wal, &Record::Abort { tx_id })?;
        fs::remove_file(tmp)?;
        sync_parent(&path)?;
    } else {
        bail!("canonical SHA matches neither recoverable old nor new image");
    }
    Ok(())
}

/// Caller-selected context; selected=None never implies a server startup.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RecoveryContext { Runtime, Startup }

/// Run server bootstrap synchronously before candle readers or writers exist.
/// Runtime recover_all never inherits this settlement-only classification.
pub(crate) fn recover_startup(root: &str) -> Result<()> {
    recover(root, RecoveryContext::Startup)
}

/// Full-recovery harness for runtime/offline semantics, even for Applied WALs.
/// Production runtime callers use recover_coordinates or the per-coordinate path.
#[cfg(test)]
pub fn recover_all(root: &str) -> Result<()> {
    recover(root, RecoveryContext::Runtime)
}

/// Startup-only stop point at a coordinate/phase boundary: SIGTERM must not wait
/// out a multi-minute recovery. Runtime recovery never consults the gate.
fn startup_interrupted(root: &str, context: RecoveryContext) -> Result<()> {
    if context == RecoveryContext::Startup
        && crate::candle_store::collection_gate::is_shutting_down(root)
    {
        return Err(crate::candle_store::collection_gate::ShuttingDown.into());
    }
    Ok(())
}

fn recover(root: &str, context: RecoveryContext) -> Result<()> {
    startup_interrupted(root, context)?;
    // A prior U30 receipt may own a coordinate needed by trash settlement.
    // Settle receipts first; both operations still precede all WAL replay.
    let phase = crate::boot_recovery_metrics::startup_phase("period_reset");
    let result = crate::candle_store::period_reset::recover_all(root);
    if let Some(p) = phase {
        p.finish(result.is_ok());
    }
    result?;
    startup_interrupted(root, context)?;
    let phase = crate::boot_recovery_metrics::startup_phase("trash");
    let result = crate::candle_trash::recover_started(root);
    if let Some(p) = phase {
        p.finish(result.is_ok());
    }
    result?;
    startup_interrupted(root, context)?;
    let phase = crate::boot_recovery_metrics::startup_phase("wal_recovery");
    let result = recover_wals(root, None, context);
    if let Some(p) = phase {
        p.finish(result.is_ok());
    }
    result
}

/// Runtime reimport retains recovery/isolation semantics without inspecting
/// another coordinate's WAL. Pending resets remain gated by check_ready below.
pub(crate) fn recover_coordinates(root: &str, coordinates: &[String]) -> Result<()> {
    let selected: BTreeSet<_> = coordinates.iter().map(|c| wal_path(root, c)).collect();
    recover_wals(root, Some(&selected), RecoveryContext::Runtime)
}

fn recover_wals(root: &str, selected: Option<&BTreeSet<PathBuf>>, context: RecoveryContext) -> Result<()> {
    let owner = StoreHandle::for_registered_root(Path::new(root))?;
    let view = owner.try_read_view()?;
    if view.selection() == StoreSelection::New {
        drop(view);
        return recover_new_wal(root, &owner.try_new_write()?, selected, context);
    }
    let permit = owner.try_legacy_write()?;
    let started = std::time::Instant::now();
    let mut wal_files = 0usize;
    let mut wal_bytes = 0u64;
    let dir = directory(root);
    if !dir.exists() {
        tracing::info!(
            wal_files,
            wal_bytes,
            elapsed_ms = started.elapsed().as_millis(),
            "candle WAL recovery complete; no candle CSV opened"
        );
        return Ok(());
    }
    // WAL filenames are hashes; PREPARE supplies the path. A damaged first frame
    // is mapped through the durable coordinate descriptor beside each journal.
    let mut items: Vec<(PathBuf, String)> = Vec::new();
    for item in fs::read_dir(&dir)? {
        startup_interrupted(root, context)?;
        let path = item?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("wal")
            || selected.is_some_and(|paths| !paths.contains(&path))
        {
            continue;
        }
        wal_files += 1;
        wal_bytes += fs::metadata(&path)?.len();
        let descriptor = path.with_extension("coordinate");
        let c = fs::read_to_string(&descriptor)
            .with_context(|| format!("read WAL coordinate {}", descriptor.display()))?;
        if crate::candle_store::period_reset::check_ready(root, &c).is_err() {
            owner.set_projection_pending(&c, Some("period_reset_incomplete"));
            continue;
        }
        items.push((path, c));
    }
    // #48 startup-only batch cleanup precedes ordinary recovery. A refusal
    // keeps the existing per-coordinate #44 isolation path.
    let mut cleaned = BTreeSet::new();
    if context == RecoveryContext::Startup && !items.is_empty() {
        let cleanup_items: Vec<(String, PathBuf)> = items
            .iter()
            .map(|(path, c)| (c.clone(), path.clone()))
            .collect();
        let outcomes = empty_wal_cleanup::startup_cleanup(
            root,
            view.selection(),
            &view,
            &owner,
            &|c| permit.check_coordinate(Path::new(root), c).map(|_| ()).map_err(Into::into),
            &cleanup_items,
        );
        drop(view);
        startup_interrupted(root, context)?;
        for (c, outcome) in outcomes {
            match outcome {
                empty_wal_cleanup::CleanupOutcome::Cleaned => {
                    cleaned.insert(c);
                }
                empty_wal_cleanup::CleanupOutcome::Refused { reason } => {
                    tracing::warn!(coordinate=%c, reason=%reason, "empty WAL cleanup refused; keeping #44 fallback");
                }
                empty_wal_cleanup::CleanupOutcome::NotCandidate => {}
            }
        }
    }
    for (path, c) in items {
        startup_interrupted(root, context)?;
        if cleaned.contains(&c) {
            continue;
        }
        if let Err(e) = recover_file(root, &path, &c, &permit) {
            if e.downcast_ref::<StoreError>()
                .is_some_and(|cause| cause.kind == ErrorKind::GenerationBusy)
            {
                // Runtime scans (kis_reimport, by_id_migration, ...) never latch.
                if context == RecoveryContext::Startup && !owner.projection_pending(&c) {
                    owner.set_projection_pending(&c, Some("generation_busy"));
                }
                continue;
            }
            if is_storage_error(&e) {
                return Err(e);
            }
            isolate(root, &c, &e, &permit)?;
        } else {
            owner.set_projection_pending(&c, None);
        }
        if matches!(
            records(&path, &permit).ok().and_then(|v| v.last().cloned()),
            Some(Record::Abort { .. })
        ) {
            let service = crate::candle_ingestion::CandleIngestionService::open(root)?;
            let key = crate::data_integrity_ledger::wal_ingestion_key(root, &c)?;
            service.requeue_wal_abort(key)?;
        }
    }
    tracing::info!(
        wal_files,
        wal_bytes,
        elapsed_ms = started.elapsed().as_millis(),
        "candle WAL recovery complete"
    );
    Ok(())
}

fn probe_owner(root: &str, c: &str) -> Result<Option<std::sync::Arc<StoreHandle>>> {
    match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => Ok(Some(owner)),
        Err(e) if e.kind == ErrorKind::OwnerMismatch && e.detail == "root is not registered" => {
            Ok(None)
        }
        Err(e) if e.is_not_found() && !wal_path(root, c).try_exists()? => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// Read-only status probe: never truncate a frame while a writer may append it.
pub fn is_committed(root: &str, c: &str) -> Result<bool> {
    let Some(owner) = probe_owner(root, c)? else {
        return Ok(false);
    };
    let view = open_read_view_with_retry(&owner)?;
    committed_in_view(root, c, &view)
}
fn committed_in_view(root: &str, c: &str, view: &ReadView) -> Result<bool> {
    match view.selection() {
        StoreSelection::New => match new_projection(root, c, view)? {
            ProjectionCheck::Satisfied => Ok(true),
            ProjectionCheck::MissingOrStaleReceipt
            | ProjectionCheck::EvidenceConflict
            | ProjectionCheck::StorageUnavailable => Ok(false),
        },
        StoreSelection::Legacy | StoreSelection::NoStore => legacy_is_committed(root, c),
    }
}
/// Reconciliation already holds exclusive admission; never reacquire shared.
pub(crate) fn is_committed_under_exclusive(
    root: &str,
    c: &str,
    lease: &crate::series_ledger_store::ExclusiveLease,
) -> Result<bool> {
    lease.check_root(Path::new(root))?;
    legacy_is_committed(root, c)
}
fn legacy_is_committed(root: &str, c: &str) -> Result<bool> {
    let bytes = match fs::read(wal_path(root, c)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let mut at = 0;
    let mut prepared = String::new();
    let mut committed = false;
    let mut applied = false;
    while let Some((record, next)) = frame(&bytes, at) {
        match record {
            Record::Prepare { tx_id, .. } => {
                prepared = tx_id;
                committed = false;
                applied = false;
            }
            Record::Commit { tx_id } if tx_id == prepared => committed = true,
            Record::Applied { tx_id } if tx_id == prepared && committed => applied = true,
            Record::Abort { .. } => {
                committed = false;
                applied = false;
            }
            _ => {}
        }
        at = next;
    }
    Ok(committed && applied)
}

/// Read-only binding for the reimport receipt. An intent may survive a crash
/// before PREPARE; callers must not invent a transaction in that case.
pub(crate) fn replacement_receipt(
    root: &str,
    c: &str,
    old: &str,
    new: &str,
) -> Result<Option<(String, bool)>> {
    let bytes = match fs::read(wal_path(root, c)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let (records, valid) = decode_records(&bytes)?;
    anyhow::ensure!(valid == bytes.len(), "incomplete WAL receipt");
    let mut result = None;
    let mut committed = false;
    for record in records {
        match record {
            Record::Prepare {
                tx_id,
                coordinate,
                old_sha,
                new_sha,
                replace_image,
                ..
            } => {
                result = (replace_image
                    && coordinate == c
                    && old_sha.as_deref() == Some(old)
                    && new_sha == new)
                    .then_some((tx_id, false));
                committed = false;
            }
            Record::Commit { tx_id } => committed = result.as_ref().is_some_and(|r| r.0 == tx_id),
            Record::Applied { tx_id } => {
                if let Some((id, applied)) = &mut result {
                    *applied = committed && *id == tx_id;
                }
            }
            Record::Abort { .. } => result = None,
        }
    }
    Ok(result)
}

/// BADROW resolution needs the real transaction plus the canonical/proof
/// binding. A receipt filename or a previously stored row alone is insufficient.
pub(crate) fn normal_row_settlement(root: &str, path: &Path, proof: &str) -> Result<Option<(String,Option<String>)>> {
    let c=coordinate(root,path)?;
    if let Err(error)=check_commit_readable(path) {
        if is_generation_busy(&error) {
            return Err(error);
        }
        return Err(error.context("recovery_conflict: isolated correction"));
    }
    let owner=StoreHandle::for_registered_root(Path::new(root))?;
    let view=open_read_view_with_retry(&owner)?;
    let mut records=Vec::new();
    if view.selection()==StoreSelection::New {
        let mut frames=frames::Frames::open(&wal_path(root,&c),&view)?;
        while let Some(frame)=frames.next()? { records.push(frame.record); }
        anyhow::ensure!(frames.complete,"incomplete correction WAL");
    } else {
        let bytes=match fs::read(wal_path(root,&c)) { Ok(b)=>b,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.into()) };
        let (decoded,valid)=decode_records(&bytes)?;
        anyhow::ensure!(valid==bytes.len(),"incomplete correction WAL");
        records=decoded;
    }
    let (mut result,mut committed,mut applied)=(None,false,false);
    let actual=file_sha(path)?;
    for record in records {
        match record {
            Record::Prepare {tx_id,coordinate,new_sha,proof_ids,..}=>{
                result=(coordinate==c && actual.as_deref()==Some(&new_sha) && proof_ids.iter().any(|id|id==proof)).then_some(tx_id);
                committed=false;applied=false;
            }
            Record::Commit{tx_id}=>{committed=result.as_ref()==Some(&tx_id);}
            Record::Applied{tx_id}=>{applied=committed && result.as_ref()==Some(&tx_id);}
            Record::Abort{..}=>{result=None;committed=false;applied=false;}
        }
    }
    let Some(tx)=result.filter(|_|committed) else {return Ok(None)};
    anyhow::ensure!(crate::series_ledger_store::paths::components(&tx).is_ok_and(|parts|parts.len()==1),"invalid correction transaction reference");
    let receipt=if applied {
        let bytes=fs::read(directory(root).join(format!("{tx}.settled.json")))?;
        let value:serde_json::Value=serde_json::from_slice(&bytes)?;
        anyhow::ensure!(value["tx_id"].as_str()==Some(&tx) && value["coordinate"].as_str()==Some(&c),"correction settlement mismatch");
        Some(sha(&bytes))
    } else {None};
    Ok(Some((tx,receipt)))
}

#[derive(Clone, Copy)]
pub enum MergeMode {
    Upsert,
    MissingOnly,
    /// U10: KIS primary can append only after the immutable old supplier segment.
    KisAfterLegacy,
    Replace,
}

pub fn merge<'a>(
    permit: &LegacyWritePermit,
    root: &str,
    path: &Path,
    new: impl Into<WriteInput<'a, Row>>,
    period: &str,
    mode: MergeMode,
) -> Result<usize> {
    let mut input = new.into();
    let new = input.take_rows()?;
    recover_coordinate(permit, root, path)?;
    let c = coordinate(root, path)?;
    let rows = merged_rows(root, path, new, period, mode)?;
    let wal = wal_path(root, &c);
    crate::candle_provenance::immutable(&wal.with_extension("coordinate"), &c)?;
    let mut image = input.with_rows(rows)?;
    image.replace_image &= matches!(mode, MergeMode::Replace);
    commit(permit, root, path, image)
}

/// Runtime dispatch is selected by the durable ACTIVE state while the shared
/// generation permit is already held. Legacy and physical-v2 are never written
/// in the same transaction.
pub fn merge_runtime<'a>(
    permit: &RuntimeWritePermit,
    root: &str,
    path: &Path,
    new: impl Into<WriteInput<'a, Row>>,
    period: &str,
    mode: MergeMode,
) -> Result<usize> {
    #[cfg(test)]
    MERGE_RUNTIME_CALLS.with(|count| count.set(count.get() + 1));
    let mut input = new.into();
    input.admit()?;
    match permit {
        RuntimeWritePermit::Legacy(legacy) => merge(legacy, root, path, input, period, mode),
        RuntimeWritePermit::New(new_permit) => {
            let total_started = Instant::now();
            let c = coordinate(root, path)?;
            tag_pre_commit_busy(
                new_permit
                    .check_coordinate(Path::new(root), &c)
                    .map_err(Into::into),
            )?;
            let wal_ready_started = Instant::now();
            let NewWalReady {
                deferred,
                previous_applied_tx,
            } = tag_pre_commit_busy(ensure_new_wal_ready_for_merge(
                new_permit,
                root,
                &c,
            ))?;
            let wal_ready_ms = wal_ready_started.elapsed().as_millis() as u64;
            // `ensure_new_wal_ready` already checked WAL/ledger readability under
            // the caller's CSV lock; read the CSV once and verify its proofs here
            // instead of repeating the same read/hash/proof pass three times.
            let deferred_handle = deferred
                .as_ref()
                .map(|_| new_permit.handle().as_ref());
            let merge_verify_started = Instant::now();
            let merged = merged_rows_inner(
                root,
                path,
                input.take_rows()?,
                period,
                mode,
                true,
                deferred.as_ref(),
                deferred_handle,
            )?;
            let merge_verify_ms = merge_verify_started.elapsed().as_millis() as u64;
            let mut image = input.with_rows(merged.rows)?;
            image.replace_image &= matches!(mode, MergeMode::Replace);
            let mut timings = CommitPhaseTimings::default();
            let rows_written = commit_new_after_recovery_prepared(
                new_permit,
                root,
                path,
                image,
                merged.old_sha,
                Some(&merged.verified_old),
                previous_applied_tx,
                Some(&mut timings),
            )?;
            let total_ms = total_started.elapsed().as_millis() as u64;
            if total_ms >= 1_000 {
                tracing::warn!(
                    event = "slow_merge_wal",
                    coordinate = %c,
                    period,
                    total_ms,
                    wal_ready_ms,
                    merge_verify_ms,
                    prestage_ms = timings.prestage_ms,
                    projection_ms = timings.projection_ms,
                    settle_ms = timings.settle_ms,
                    rows_written,
                    "slow WAL merge breakdown"
                );
            }
            Ok(rows_written)
        }
    }
}

struct MergedRows {
    rows: Vec<Row>,
    old_sha: Option<Option<String>>,
    verified_old: BTreeMap<i64, Row>,
}

fn merged_rows(
    root: &str,
    path: &Path,
    new: Vec<Row>,
    period: &str,
    mode: MergeMode,
) -> Result<Vec<Row>> {
    merged_rows_inner(root, path, new, period, mode, false, None, None).map(|merged| merged.rows)
}

/// BT #154 / D548: US LS g3204 price display precision (spec Object 15.8,
/// example "230.9600" = 4 decimal places) gives a half-unit tolerance of 0.00005.
/// Domestic KRW integer display keeps the existing 0.5 half-won bound.
const US_LS_PRICE_HALF_UNIT: f64 = 0.00005;
const KRW_PRICE_HALF_UNIT: f64 = 0.5;

fn price_differs(old: f64, new: f64, tolerance: f64) -> bool {
    // NaN/Inf must fail closed (the previous ensure!(abs <= 0.5) rejected NaN).
    !((old - new).abs() <= tolerance)
}

/// One shared overlap comparison policy. Existing domestic/KIS/LS recovery
/// guards use `preserved`; US daily-family checks use the coordinate-derived
/// LS display half-unit. The US D LS Upsert guard is the only automatic hook.
#[derive(Clone, Copy)]
struct OverlapPriceRule {
    preserved: f64,
    us_daily_family: Option<f64>,
    us_daily_ls_upsert: bool,
}

fn overlap_price_rule(coordinate: &str, period: &str) -> OverlapPriceRule {
    let us = coordinate.starts_with("candle-store/us/");
    OverlapPriceRule {
        preserved: KRW_PRICE_HALF_UNIT,
        us_daily_family: (us && matches!(period, "D" | "W" | "M" | "Y"))
            .then_some(US_LS_PRICE_HALF_UNIT),
        us_daily_ls_upsert: us && period == "D",
    }
}

impl OverlapPriceRule {
    fn preserved_close_differs(self, old: f64, new: f64) -> bool {
        price_differs(old, new, self.preserved)
    }
    fn preserved_ohlc_differs(self, a: &Row, b: &Row) -> bool {
        Self::ohlc_differs_with(self.preserved, a, b)
    }
    fn us_daily_ls_upsert_active(self) -> bool {
        self.us_daily_ls_upsert
    }
    fn us_daily_close_differs(self, old: f64, new: f64) -> bool {
        self.us_daily_family
            .is_some_and(|tolerance| price_differs(old, new, tolerance))
    }
    fn ohlc_differs_with(tolerance: f64, a: &Row, b: &Row) -> bool {
        [
            (a.candle.open, b.candle.open),
            (a.candle.high, b.candle.high),
            (a.candle.low, b.candle.low),
            (a.candle.close, b.candle.close),
        ]
        .iter()
        .any(|(a, b)| price_differs(*a, *b, tolerance))
    }
}

/// BT #154 / D548: shared adjusted-price overlap comparison for a US daily-family
/// coordinate (D/W/M/Y), used by the WAL and US W/M/Y period collection.
pub(crate) fn adjusted_price_overlap_differs(
    coordinate: &str,
    period: &str,
    old: f64,
    new: f64,
) -> bool {
    overlap_price_rule(coordinate, period)
        .us_daily_family
        .is_some_and(|tolerance| price_differs(old, new, tolerance))
}

pub(crate) fn overlap_close_differs(
    coordinate: &str,
    period: &str,
    old: f64,
    new: f64,
) -> bool {
    overlap_price_rule(coordinate, period).preserved_close_differs(old, new)
}

/// Shared domestic 0.5 half-won bound for KRX finality witness comparison.
pub(crate) fn krx_price_differs(old: f64, new: f64) -> bool {
    price_differs(old, new, KRW_PRICE_HALF_UNIT)
}

/// Call-local cache for proof decode, response timestamps, and boundary-plan
/// finality decisions shared by all overlapping KIS/US rows of one merge.
#[derive(Default)]
struct ProofFinalityCache {
    proofs: HashMap<String, crate::candle_provenance::Proof>,
    response_at: HashMap<String, Option<chrono::DateTime<chrono::Utc>>>,
    boundary_decisions: HashMap<(String, String, String, chrono::NaiveDate, i64), Option<bool>>,
}
impl ProofFinalityCache {
    fn new() -> Self {
        Self::default()
    }
    fn proof(&mut self, root: &str, proof_id: &str) -> Result<&crate::candle_provenance::Proof> {
        if !self.proofs.contains_key(proof_id) {
            let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
                crate::candle_provenance::path(root, proof_id),
            )?)?;
            self.proofs.insert(proof_id.to_owned(), proof);
        }
        Ok(&self.proofs[proof_id])
    }
    fn response_at(
        &mut self,
        root: &str,
        row: &Row,
    ) -> Result<Option<chrono::DateTime<chrono::Utc>>> {
        if let Some(at) = self.response_at.get(&row.proof_id) {
            return Ok(*at);
        }
        let at = {
            let proof = self.proof(root, &row.proof_id)?;
            proof
                .provider_proofs
                .iter()
                .filter_map(|p| {
                    chrono::DateTime::parse_from_rfc3339(&p.response_at)
                        .ok()
                        .map(|d| d.with_timezone(&chrono::Utc))
                })
                .min()
        };
        self.response_at.insert(row.proof_id.clone(), at);
        Ok(at)
    }
    fn us_daily_response_at(&mut self, root: &str, row: &Row) -> Result<Option<i64>> {
        Ok(self.response_at(root, row)?.map(|at| at.timestamp()))
    }
    fn boundary_decision(
        &mut self,
        root: &str,
        session: &str,
        venue: &str,
        date: chrono::NaiveDate,
        at: chrono::DateTime<chrono::Utc>,
        period: &str,
    ) -> Option<bool> {
        use crate::candle_due::Decision;
        let key = (
            session.to_owned(),
            venue.to_owned(),
            period.to_owned(),
            date,
            at.timestamp(),
        );
        if let Some(cached) = self.boundary_decisions.get(&key) {
            return *cached;
        }
        let verdict = match krx_finality::cached_expectation_engine(root) {
            Ok(engine) => match engine.expected_periods(
                session,
                venue,
                period,
                crate::candle_expectations::DateRange {
                    start: date,
                    end: date,
                    as_of: at,
                },
            ) {
                Ok(outcome) => match Decision::from_outcome(outcome) {
                    Decision::Due { .. } => Some(true),
                    Decision::Forming { .. } => Some(false),
                    _ => None,
                },
                Err(_) => None,
            },
            Err(_) => None,
        };
        self.boundary_decisions.insert(key, verdict);
        verdict
    }
    fn kis_row_finality(
        &mut self,
        root: &str,
        venue: &str,
        period: &str,
        row: &Row,
    ) -> Result<Option<bool>> {
        let (archived, finality) = {
            let proof = self.proof(root, &row.proof_id)?;
            let archived = krx_finality::applies(&proof.coordinate, period)
                && krx_finality::archived(period, row.candle.ts)?;
            let finality = match &proof.krx_finality {
                Some(map) => Some(map.get(&row.content_hash()).copied()),
                None => None,
            };
            (archived, finality)
        };
        if archived {
            return Ok(Some(true));
        }
        if let Some(verdict) = finality {
            return Ok(verdict);
        }
        let response_ats: Vec<String> = self
            .proof(root, &row.proof_id)?
            .provider_proofs
            .iter()
            .map(|page| page.response_at.clone())
            .collect();
        let date = chrono::DateTime::from_timestamp(row.candle.ts, 0)
            .context("invalid KIS overlap timestamp")?
            .date_naive();
        let session = match venue {
            "nxt" => "NX",
            "unified" => "UN",
            _ => "J",
        };
        let mut confirmed = true;
        let mut unknown = response_ats.is_empty();
        for response_at in response_ats {
            let Ok(at) = chrono::DateTime::parse_from_rfc3339(&response_at) else {
                unknown = true;
                continue;
            };
            let at = at.with_timezone(&chrono::Utc);
            match self.boundary_decision(root, session, venue, date, at, period) {
                Some(true) => {}
                Some(false) => confirmed = false,
                None => unknown = true,
            }
        }
        Ok((!unknown).then_some(confirmed))
    }
}

fn us_daily_proof_response_at(
    root: &str,
    row: &Row,
    cache: &mut BTreeMap<String, Option<i64>>,
) -> Result<Option<i64>> {
    if let Some(at) = cache.get(&row.proof_id) {
        return Ok(*at);
    }
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
        crate::candle_provenance::path(root, &row.proof_id),
    )?)?;
    let at = proof
        .provider_proofs
        .iter()
        .filter_map(|p| {
            chrono::DateTime::parse_from_rfc3339(&p.response_at)
                .ok()
                .map(|d| d.timestamp())
        })
        .min();
    cache.insert(row.proof_id.clone(), at);
    Ok(at)
}

/// Exclude unsettled/forming D bars using the existing storage settlement
/// boundary definition (us_candle_store.rs:1450-1497 premature_daily_bar_dates).
/// Boundary equality is conservatively treated as unsettled so provisional rows
/// can still be healed by a later settled response.
pub(crate) fn us_row_settled(
    root: &str,
    row: &Row,
    period: &str,
    cache: &mut BTreeMap<String, Option<i64>>,
) -> Result<bool> {
    let Some(date) = chrono::DateTime::from_timestamp(
        crate::candle_store::normalize_daily_ts(row.candle.ts),
        0,
    )
    .map(|at| at.date_naive())
    else {
        return Ok(false);
    };
    Ok(us_daily_proof_response_at(root, row, cache)?
        .is_some_and(|at| at > crate::us_candle_store::daily_storage_settled_at(date, period)))
}

fn us_row_settled_cached(
    root: &str,
    row: &Row,
    period: &str,
    cache: &mut ProofFinalityCache,
) -> Result<bool> {
    let Some(date) = chrono::DateTime::from_timestamp(
        crate::candle_store::normalize_daily_ts(row.candle.ts),
        0,
    )
    .map(|at| at.date_naive())
    else {
        return Ok(false);
    };
    Ok(cache
        .us_daily_response_at(root, row)?
        .is_some_and(|at| at > crate::us_candle_store::daily_storage_settled_at(date, period)))
}

fn us_daily_row_settled_cached(
    root: &str,
    row: &Row,
    cache: &mut ProofFinalityCache,
) -> Result<bool> {
    us_row_settled_cached(root, row, "D", cache)
}

fn latch_deferred_existing_failure(handle: &StoreHandle, c: &str, error: &anyhow::Error) {
    let reason = if is_storage_error(error) && !is_generation_busy(error) {
        "projection_unavailable"
    } else {
        "evidence_conflict"
    };
    crate::boot_recovery_metrics::reason(reason);
    if crate::boot_recovery_metrics::detail_warning() {
        tracing::warn!(coordinate = c, reason, error = %format!("{error:#}"), "M2 delayed evidence verification failed");
    }
    handle.set_projection_pending(c, Some(reason));
}

fn merged_rows_inner(
    root: &str,
    path: &Path,
    new: Vec<Row>,
    period: &str,
    mode: MergeMode,
    readability_already_checked: bool,
    deferred: Option<&DeferredWalCheck>,
    deferred_handle: Option<&StoreHandle>,
) -> Result<MergedRows> {
    let c = coordinate(root, path)?;
    let overlap_rule = overlap_price_rule(&c, period);
    let mut proof_finality = ProofFinalityCache::new();
    // Only the deferred existing-CSV read/hash/parse/proof verification stage
    // preserves the old ensure_new_wal_ready projection_pending latch. Later
    // merge-stage errors (replace guard, gate, new rows) must never latch.
    let existing = (|| -> Result<(Vec<Row>, Option<Option<String>>)> {
        let (old, old_sha) = if readability_already_checked {
            match fs::read_to_string(path) {
                Ok(body) => {
                    let old_sha = sha(body.as_bytes());
                    if let Some(expected) = deferred {
                        if old_sha != expected.new_sha {
                            bail!("recovery_conflict: WAL/CSV checksum mismatch for {c}");
                        }
                    }
                    let rows = body.lines().map(Row::parse).collect::<Result<Vec<_>>>()?;
                    (rows, Some(Some(old_sha)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if deferred.is_some() {
                        bail!("recovery_conflict: WAL/CSV checksum mismatch for {c}");
                    }
                    (Vec::new(), Some(None))
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            (crate::candle_csv::read(path)?, None)
        };
        crate::candle_authority::verify_received(
            root,
            &c,
            &mut crate::candle_authority::Rows::Slice(&old),
            deferred.map(|expected| expected.proof_ids.as_slice()),
        )?;
        Ok((old, old_sha))
    })();
    let (old, old_sha) = match existing {
        Ok(existing) => existing,
        Err(error) => {
            if let (Some(_), Some(handle)) = (deferred, deferred_handle) {
                latch_deferred_existing_failure(handle, &c, &error);
            }
            return Err(error);
        }
    };
    let mut map: BTreeMap<i64, Row> = BTreeMap::new();
    let mut verified_old: BTreeMap<i64, Row> = BTreeMap::new();
    for mut row in old {
        let orig_ts = row.candle.ts;
        normalize(&mut row, period)?;
        if readability_already_checked {
            if row.candle.ts == orig_ts {
                verified_old.insert(row.candle.ts, row.clone());
            } else {
                verified_old.remove(&orig_ts);
                verified_old.remove(&row.candle.ts);
            }
        }
        map.insert(row.candle.ts, row);
    }
    let gate = crate::us_ticker_identity::CoordinateGate::prepare(root, &c)?;
    // Existing contamination belongs to the explicit, lossless migration.
    // Never silently discard stored bytes during an ordinary provider write.
    anyhow::ensure!(
        !gate.any_excluded(map.values().map(|r| &r.candle))?,
        "ticker_identity_boundary: run TR-1 migration before updating contaminated history"
    );
    let mut incoming = Vec::with_capacity(new.len());
    for r in new {
        if gate.excluded(&r.candle)? {
            tracing::warn!(coordinate=%c, ts=r.candle.ts, reason="ticker_identity_boundary", "provider row excluded at WAL");
        } else {
            incoming.push(r);
        }
    }
    let new = incoming;
    let replacing = matches!(mode, MergeMode::Replace);
    if replacing && new.len().saturating_mul(2) < map.len() {
        bail!("replace_write refused: partial history");
    }
    if replacing {
        map.clear();
    }
    let transition = matches!(mode, MergeMode::KisAfterLegacy);
    anyhow::ensure!(
        !transition
            || [
                "candle-store/krx/",
                "candle-store/nxt/",
                "candle-store/unified/",
                "candle-store/index/krx/"
            ]
            .iter()
            .any(|p| c.starts_with(p)),
        "KIS transition is domestic equity/index only"
    );
    let bucket = |ts: i64| -> Result<String> {
        let date = chrono::DateTime::from_timestamp(
            ts + if period.ends_with('m') { crate::util::KST_OFFSET_SECS } else { 0 },
            0,
        )
        .context("invalid transition timestamp")?;
        Ok(date
            .format(match period {
                "W" => "%G-W%V",
                "M" => "%Y-%m",
                "Y" => "%Y",
                _ => "%Y-%m-%d",
            })
            .to_string())
    };
    // The timestamp-sorted map makes the latest non-KIS row the lexicographic
    // maximum bucket. Validating the first boundary too preserves the original
    // invalid-timestamp error for any non-KIS row without allocating per row.
    let boundary = match (
        map.values().find(|r| r.source != "kis"),
        map.values().rev().find(|r| r.source != "kis"),
    ) {
        (Some(first), Some(last)) => {
            bucket(first.candle.ts)?;
            Some(bucket(last.candle.ts)?)
        }
        _ => None,
    };
    // P5-i F1 / P5-b: date labels can differ within the same period. Never
    // silently freeze a provisional LS tail or append beyond an unproved tail.
    // Check before mutating the map so a held coordinate commits no mixed rows.
    if transition && matches!(period, "W" | "M" | "Y") {
        if let Some(boundary) = &boundary {
            let venue = if c.starts_with("candle-store/index/krx/") {
                "krx"
            } else {
                c.split('/').nth(1).context("missing KIS venue")?
            };
            for prev in map.values().filter(|r| r.source != "kis") {
                if bucket(prev.candle.ts)? != *boundary {
                    continue;
                }
                let proven_final = !prev.proof_id.is_empty()
                    && proof_finality
                        .kis_row_finality(root, venue, period, prev)
                        .ok()
                        .flatten()
                        == Some(true);
                let differing = new.iter().find(|row| {
                    bucket(row.candle.ts).is_ok_and(|b| b == *boundary)
                        // Reuse the P5-b LS overlap close tolerance.
                        && overlap_rule.preserved_close_differs(prev.candle.close, row.candle.close)
                });
                if !proven_final || differing.is_some() {
                    let new_close = differing.map(|row| row.candle.close);
                    return Err(crate::basis_change::mismatch(
                        "basis_mismatch: LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리",
                        Some(boundary.clone()),
                        Some(prev.candle.close),
                        new_close,
                    ));
                }
            }
        }
    }
    // D already has an exact timestamp index. Period labels can differ, so
    // build the KIS bucket index once and maintain it as observations replace.
    let mut kis_buckets = BTreeMap::new();
    if krx_finality::applies(&c, period) && period != "D" {
        for prev in map.values().filter(|r| r.source == "kis") {
            kis_buckets.entry(bucket(prev.candle.ts)?).or_insert(prev.candle.ts);
        }
    }
    let mut non_kis_legacy = 0usize;
    let mut non_kis_bases: HashMap<String, usize> = HashMap::new();
    for prev in map.values().filter(|r| r.source != "kis") {
        if prev.source == "legacy_unattributed" {
            non_kis_legacy += 1;
        }
        *non_kis_bases.entry(prev.price_basis.clone()).or_insert(0) += 1;
    }
    for mut row in new {
        normalize(&mut row, period)?;
        let mut replaced_ts = None;
        if krx_finality::applies(&c, period) && row.source == "kis" {
            let prior_ts = if period == "D" {
                map.get(&row.candle.ts).filter(|prev| prev.source == "kis").map(|prev| prev.candle.ts)
            } else {
                kis_buckets.get(&bucket(row.candle.ts)?).copied()
            };
            if let Some(prior_ts) = prior_ts {
                let prev = &map[&prior_ts];
                let old_final = proof_finality.kis_row_finality(root, "krx", period, prev)?;
                if old_final != Some(false) && overlap_rule.preserved_ohlc_differs(prev, &row) {
                    return Err(crate::basis_change::mismatch(
                        "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
                        Some(bucket(row.candle.ts)?),
                        Some(prev.candle.close),
                        Some(row.candle.close),
                    ));
                }
                // Retries/late responses cannot roll back a newer observation or
                // turn an already protected row back into a provisional row.
                if proof_finality.response_at(root, &row)?
                    < proof_finality.response_at(root, prev)?
                    || old_final == Some(true)
                        && proof_finality.kis_row_finality(root, "krx", period, &row)?
                            != Some(true)
                {
                    continue;
                }
                if prior_ts != row.candle.ts { replaced_ts = Some(prior_ts); }
            }
        }
        if transition {
            // U16: index legacy segments are immutable even when scales differ.
            // Do not compare LS values as evidence about KIS-to-KIS equivalence.
            if c.starts_with("candle-store/index/krx/")
                && boundary
                    .as_ref()
                    .is_some_and(|b| bucket(row.candle.ts).is_ok_and(|d| d <= *b))
            {
                continue;
            }
            anyhow::ensure!(
                row.source == "kis",
                "KIS transition requires KIS provenance"
            );
            // Same timestamp/window and 0.5 tolerance as the LS overlap guard.
            // Confirmed KIS observations must agree. Unknown finality also
            // holds conservatively for U10; only proven forming observations
            // may change freely as they become final.
            // Abort before committing any newer rows staged in this merge.
            if let Some(prev) = map.get(&row.candle.ts) {
                if overlap_rule.preserved_close_differs(prev.candle.close, row.candle.close) {
                    let is_krx_index = c.starts_with("candle-store/index/krx/");
                    let venue = if is_krx_index {
                        "krx"
                    } else {
                        c.split('/').nth(1).context("missing KIS venue")?
                    };
                    let guarded_kis_overlap = prev.source == "kis"
                        && (is_krx_index || matches!(period, "D" | "W" | "M" | "Y"))
                        && match (
                            proof_finality.kis_row_finality(root, venue, period, prev)?,
                            proof_finality.kis_row_finality(root, venue, period, &row)?,
                        ) {
                            (Some(old_final), Some(new_final)) => {
                                old_final && (is_krx_index || new_final)
                            }
                            _ => true,
                        };
                    if prev.source != "kis" || guarded_kis_overlap {
                        return Err(crate::basis_change::mismatch(
                            "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
                            Some(bucket(row.candle.ts)?),
                            Some(prev.candle.close),
                            Some(row.candle.close),
                        ));
                    }
                }
            }
            if boundary
                .as_ref()
                .is_some_and(|b| bucket(row.candle.ts).is_ok_and(|d| d <= *b))
            {
                continue;
            }
        }
        if row.source == "kis" && !transition {
            let basis_mismatch = non_kis_legacy > 0
                || non_kis_bases.len() > 1
                || non_kis_bases
                    .keys()
                    .next()
                    .is_some_and(|basis| basis != &row.price_basis);
            if basis_mismatch {
                return Err(crate::basis_change::mismatch(
                    "basis_mismatch: existing basis unproved/incompatible",
                    None,
                    None,
                    None,
                ));
            }
            if let Some(prev) = map.get(&row.candle.ts) {
                if prev.source == "ls" && overlap_rule.preserved_close_differs(prev.candle.close, row.candle.close) {
                    return Err(crate::basis_change::mismatch(
                        "basis_mismatch: LS/KIS overlap close differs",
                        Some(bucket(row.candle.ts)?),
                        Some(prev.candle.close),
                        Some(row.candle.close),
                    ));
                }
                // KRX provisional KIS observations may be corrected in either
                // normal writer mode. LS and other axes retain missing-only semantics.
                if prev.source != "kis" || !krx_finality::applies(&c, period) {
                    continue;
                }
            }
        }
        if matches!(mode, MergeMode::MissingOnly) && map.contains_key(&row.candle.ts) {
            continue;
        }
        if let Some(prev) = map.get(&row.candle.ts) {
            if row.source == "legacy_unattributed" && prev.source != "legacy_unattributed" {
                continue;
            }
            if prev.source == "kis" && row.source == "ls" && prev.price_basis != row.price_basis {
                return Err(crate::basis_change::mismatch(
                    "basis_mismatch: LS recovery basis differs",
                    None,
                    None,
                    None,
                ));
            }
            // BT #154: scope is US D only (us_daily_ls_upsert_active).
            // W/M/Y, backfill W/M/Y and minute deepen stay on their existing paths.
            if matches!(mode, MergeMode::Upsert)
                && overlap_rule.us_daily_ls_upsert_active()
                && prev.source == "ls"
                && row.source == "ls"
                && prev.price_basis == "adjusted"
                && row.price_basis == "adjusted"
                && !prev.proof_id.is_empty()
                && !row.proof_id.is_empty()
                && us_daily_row_settled_cached(root, prev, &mut proof_finality)?
                && us_daily_row_settled_cached(root, &row, &mut proof_finality)?
                && overlap_rule.us_daily_close_differs(prev.candle.close, row.candle.close)
            {
                return Err(crate::basis_change::mismatch(
                    "basis_mismatch: LS adjusted-price overlap close differs",
                    Some(bucket(row.candle.ts)?),
                    Some(prev.candle.close),
                    Some(row.candle.close),
                ));
            }
        }
        // Mutate the row and its bucket index only after every skip guard.
        if let Some(prior_ts) = replaced_ts {
            map.remove(&prior_ts);
            kis_buckets.remove(&bucket(prior_ts)?);
        }
        if row.source == "kis" && krx_finality::applies(&c, period) && period != "D" {
            kis_buckets.insert(bucket(row.candle.ts)?, row.candle.ts);
        }
        if let Some(prev) = map.get(&row.candle.ts) {
            if prev.source != "kis" {
                if prev.source == "legacy_unattributed" {
                    non_kis_legacy = non_kis_legacy.saturating_sub(1);
                }
                if let Some(count) = non_kis_bases.get_mut(&prev.price_basis) {
                    *count -= 1;
                    if *count == 0 {
                        non_kis_bases.remove(&prev.price_basis);
                    }
                }
            }
        }
        if row.source != "kis" {
            if row.source == "legacy_unattributed" {
                non_kis_legacy += 1;
            }
            *non_kis_bases.entry(row.price_basis.clone()).or_insert(0) += 1;
        }
        map.insert(row.candle.ts, row);
    }
    let mut buckets: BTreeMap<i64, Row> = BTreeMap::new();
    use chrono::Datelike;
    for (ts, row) in map {
        let day = chrono::DateTime::from_timestamp(ts, 0);
        let key = match (period, day) {
            ("W", Some(d)) => i64::from(d.iso_week().year()) * 100 + i64::from(d.iso_week().week()),
            ("M", Some(d)) => i64::from(d.year()) * 100 + i64::from(d.month()),
            ("Y", Some(d)) => i64::from(d.year()),
            _ => ts,
        };
        buckets.insert(key, row);
    }
    Ok(MergedRows {
        rows: buckets.into_values().collect(),
        old_sha,
        verified_old,
    })
}
fn normalize(row: &mut Row, period: &str) -> Result<()> {
    if crate::candle_store::minute_ncnt(period).is_none() {
        let ts = crate::candle_store::normalize_daily_ts(row.candle.ts);
        if ts != row.candle.ts {
            if row.source != "legacy_unattributed" {
                bail!("attributed daily timestamp must already be normalized");
            }
            row.candle.ts = ts;
            row.seal();
        }
    }
    Ok(())
}

/// Finality belongs to the provider observation, not the later merge time.
/// Reuse the recorded response time and the existing calendar settlement rule;
/// missing evidence is unknown, never evidence that a candle was forming.
fn kis_row_finality(root: &str, venue: &str, period: &str, row: &Row) -> Result<Option<bool>> {
    let mut cache = ProofFinalityCache::new();
    cache.kis_row_finality(root, venue, period, row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_error_chain_preserves_multibyte_boundaries() {
        for (prefix_len, suffix, kept_suffix) in [(508, "한🙂tail", ""), (505, "🙂한tail", "🙂")]
        {
            let error = anyhow::Error::msg(format!("{}{suffix}", "x".repeat(prefix_len)));
            let detail = bounded_error_chain(&error);
            assert_eq!(
                detail,
                format!("{}{kept_suffix}...", "x".repeat(prefix_len))
            );
            assert!(detail.len() <= 512);
        }
    }

    #[test]
    fn cal0_fix2_same_text_without_store_error_is_not_preflight() {
        let detail = "market calendar proof absent for us:regular on 20120116";
        let plain = anyhow::anyhow!(detail);
        assert!(calendar_projection_preflight(&plain, false).is_none());
        let wrapped = plain.context("projection failed for fixture, committed=false");
        assert!(calendar_projection_preflight(&wrapped, false).is_none());
        let untyped_date = StoreError::new(ErrorKind::StorageUnavailable, detail);
        assert!(calendar_projection_preflight(&untyped_date.into(), false).is_none());
        let mut typed = StoreError::new(ErrorKind::StorageUnavailable, detail);
        typed.missing_calendar_date = chrono::NaiveDate::from_ymd_opt(2012, 1, 16);
        let typed: anyhow::Error = typed.into();
        assert_eq!(
            calendar_projection_preflight(&typed, false)
                .unwrap()
                .missing_date,
            chrono::NaiveDate::from_ymd_opt(2012, 1, 16).unwrap()
        );
        assert!(calendar_projection_preflight(&typed, true).is_none());
        let io = StoreError::storage(detail, std::io::Error::other("fixture I/O"));
        assert!(calendar_projection_preflight(&io.into(), false).is_none());
    }

    use crate::{
        candle::Candle,
        candle_ingestion::{EndProof, ProviderProof},
    };
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    fn root(name: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("n7d-{name}"))
    }
    fn candle(ts: i64, close: f64) -> Candle {
        Candle::new(ts, close, close + 1.0, close - 1.0, close, 100.0)
    }
    fn series(root: &str) -> PathBuf {
        Path::new(root).join("candle-store/krx/D/005930.csv")
    }
    fn proof_rows(root: &str, path: &Path, source: &str, rows: &[Candle]) -> Vec<Row> {
        proof_rows_at(root, path, source, rows, "2026-09-06T00:00:00Z")
    }
    fn proof_rows_at(
        root: &str,
        path: &Path,
        source: &str,
        rows: &[Candle],
        response_at: &str,
    ) -> Vec<Row> {
        let raw = r#"{"rsp_cd":"00000","fixture":"local only"}"#;
        crate::candle_provenance::attribute_with(
            root,
            &coordinate(root, path).unwrap(),
            rows,
            "D",
            vec![ProviderProof {
                provider: source.into(),
                endpoint_tr: if source == "ls" {
                    "t8451"
                } else {
                    "FHKST03010100"
                }
                .into(),
                request_date_start: "20260901".into(),
                request_date_end: "20260905".into(),
                request_hash: sha(b"fixture GET query"),
                raw_response: raw.into(),
                response_hash: sha(raw.as_bytes()),
                response_at: response_at.into(),
                end_proof: Some(EndProof::TrContN),
                ..Default::default()
            }],
        )
        .unwrap()
    }
    const DAY: i64 = 1788220800; // 2026-09-01T00:00:00Z (date, never host timezone).

    #[test]
    #[ignore = "F2 explicit release performance measurement"]
    fn f2_merge_release_performance() {
        let root_dir = root("f2-perf");
        let root = root_dir.as_str().to_owned();
        for period in ["D", "W"] {
            let path = Path::new(&root).join(format!("candle-store/krx/{period}/005930.csv"));
            for n in [2000, 5000, 10000] {
                let stride = if period == "D" { 86400 } else { 7*86400 };
                let candles: Vec<_> = (0..n).map(|i| candle(DAY - (n-i) as i64 * stride, 100.)).collect();
                let rows = proof_rows(&root, &path, "kis", &candles);
                let start = Instant::now();
                let merged = merged_rows(&root, &path, rows, period, MergeMode::Replace).unwrap();
                println!("F2 Replace {period} n={n} seconds={:.6}", start.elapsed().as_secs_f64());
                assert_eq!(merged.len(), n);
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn u10_runtime_recovery_parser_busy_does_not_latch_global_trust() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        let permit = owner.try_new_write().unwrap();
        let entry = permit.view().metadata_entry(&c).unwrap().unwrap();
        let files = [path, wal_path(&root, &c), Path::new(&root)
            .join(crate::series_ledger_store::paths::NAMESPACE).join(entry.payload_ref)];
        let before: Vec<_> = files.iter().map(|p| fs::read(p).unwrap()).collect();
        let parser = owner.parse.lock().unwrap();
        // The real New scan has already acquired its permit, exactly the
        // boundary where runtime recovery can contend with another reader.
        let error = recover_new_wal(&root, &permit, None, RecoveryContext::Runtime).unwrap_err();
        assert_eq!(error.downcast_ref::<StoreError>().unwrap().kind, ErrorKind::GenerationBusy);
        drop(parser);
        let startup = crate::series_ledger_store::Startup { owner: Some(owner.clone()), error: None };
        let readiness = startup.readiness();
        println!("runtime parser contention readiness after release: {readiness}");
        assert!(owner.check_startup_write().is_ok(), "runtime contention latched: {error:#}");
        assert_eq!(readiness["ready"], true);
        assert_eq!(before, files.iter().map(|p| fs::read(p).unwrap()).collect::<Vec<_>>());
        drop(permit);
        recover_all(&root).unwrap();
        assert_eq!(startup.readiness()["ready"], true);
        assert_eq!(owner.recovery_status()["pending_count"], 0);
        assert_eq!(before, files.iter().map(|p| fs::read(p).unwrap()).collect::<Vec<_>>());
    }

    #[test]
    fn b44_completed_wal_truncated_to_zero_is_a_recovery_conflict() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        crate::provider_bad_rows::tests::initialize(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000020.csv");
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        let wal = wal_path(&root, &c);
        let (tx, sha) = test_committed_receipt(&root, &c);
        let view = owner.try_read_view().unwrap();
        let receipt = view.coordinate(&c).unwrap().envelope.projection_receipt.unwrap();
        assert_eq!((receipt.tx_id, receipt.new_sha), (tx, sha));
        drop(view);
        let filter = crate::provider_bad_rows::Filter {
            symbol: Some("000020".into()),
            ..Default::default()
        };
        let now = chrono::Utc::now();
        check_readable(&path).unwrap();
        let summary = crate::provider_bad_rows::summary(&root, &filter, now).unwrap();
        assert_eq!(summary["approved_excluded_count"], 1);

        let parked_wal = wal.with_extension("parked-wal");
        fs::rename(&wal, &parked_wal).unwrap();
        check_readable(&path).unwrap();
        assert_eq!(crate::provider_bad_rows::summary(&root, &filter, now).unwrap(), summary);
        fs::rename(&parked_wal, &wal).unwrap();

        fs::OpenOptions::new().write(true).open(&wal).unwrap().set_len(0).unwrap();
        let direct = check_readable(&path);
        let warm = crate::provider_bad_rows::summary(&root, &filter, now);
        assert!(format!("{:#}", direct.unwrap_err()).contains("recovery_conflict: damaged WAL"));
        assert!(format!("{:#}", warm.unwrap_err()).contains("recovery_conflict: damaged WAL"));
    }

    #[test]
    fn readable_under_exclusive_does_not_self_contend_and_keeps_fail_closed_checks() {
        use crate::series_ledger_store::ExclusivePurpose::ReconcileLegacy;
        let root_dir = root("readable-exclusive");
        let other_dir = root("readable-exclusive-other");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        merge(
            &permit,
            &root,
            &path,
            vec![Row::legacy(candle(DAY, 100.))],
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        drop(permit);
        let c = coordinate(&root, &path).unwrap();
        // Legacy reconciliation scans files with no WAL receipt; only then does
        // `readable` reach the shared read view.
        fs::remove_file(wal_path(&root, &c)).unwrap();
        let lease = owner.try_exclusive(ReconcileLegacy).unwrap();
        // The shared-read path contends with the caller's own exclusive lease.
        assert!(!readable(&path));
        assert!(readable_under_exclusive(&path, &lease));
        // Coordinates outside `candle-store` fail closed.
        assert!(!readable_under_exclusive(
            &Path::new(&root).join("other/005930.csv"),
            &lease
        ));
        // A lease on a different root cannot vouch for this root.
        let other_root = other_dir.as_str().to_owned();
        let other_owner = crate::series_ledger_store::test_owner(&other_root);
        let other_lease = other_owner.try_exclusive(ReconcileLegacy).unwrap();
        assert!(!readable_under_exclusive(&path, &other_lease));
        drop(other_lease);
        // Pending projection recovery still blocks readability.
        owner.set_projection_pending(&c, Some("recovery_conflict"));
        assert!(!readable_under_exclusive(&path, &lease));
        owner.set_projection_pending(&c, None);
        assert!(readable_under_exclusive(&path, &lease));
    }

    #[test]
    fn p5b_kis_transition_preserves_legacy_segment_and_updates_kis_days() {
        let root_dir = root("p5b-cutover");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let old = vec![Row::legacy(candle(DAY, 100.))];
        merge(&permit, &root, &path, old, "D", MergeMode::Upsert).unwrap();
        let before = fs::read(&path).unwrap();
        let incoming = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY, 100.5), candle(DAY + 86400, 101.)],
        );
        merge(
            &permit,
            &root,
            &path,
            incoming,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].source, "legacy_unattributed");
        assert_eq!(rows[0].candle.close, 100.);
        assert_eq!(rows[1].source, "kis");
        assert!(fs::read(&path).unwrap().starts_with(&before));
        let duplicate = proof_rows(&root, &path, "kis", &[candle(DAY + 86400, 101.5)]);
        merge(
            &permit,
            &root,
            &path,
            duplicate,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let updated = crate::candle_csv::read(&path).unwrap();
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[0].candle.close, 100.);
        assert_eq!(updated[1].candle.close, 101.5);
        assert_eq!(updated[1].source, "kis");
        assert!(fs::read(&path).unwrap().starts_with(&before));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn p5i_f1_ls_last_period_hold_covers_index_and_equity() {
        for coordinate in ["candle-store/index/krx/M/001.csv", "candle-store/krx/M/005930.csv"] {
            let root_dir = root("p5i-f1-ls-tail");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let path = Path::new(&root).join(coordinate);
            let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
            let ls = proof_rows_at(&root, &path, "ls", &[candle(DAY, 100.)], "2026-09-02T08:00:00Z");
            merge(&permit, &root, &path, ls, "M", MergeMode::Upsert).unwrap();
            let before = fs::read(&path).unwrap();
            // Same close, different high/volume and DATE LABEL in September;
            // the existing same-ts close guard cannot catch this provisional LS.
            let mut final_month = candle(DAY + 29 * 86400, 100.);
            final_month.high = 110.;
            final_month.volume = 3000.;
            let incoming = proof_rows_at(&root, &path, "kis",
                &[candle(DAY + 30 * 86400, 105.), final_month], "2026-11-02T08:00:00Z");
            let err = merge(&permit, &root, &path, incoming, "M", MergeMode::KisAfterLegacy).unwrap_err();
            assert!(err.to_string().contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
            assert_eq!(fs::read(&path).unwrap(), before, "held coordinate must have zero mixed rows");

            // F2: the same LS tail is now proved closed. Only the P5-b close
            // tolerance gates the transition; high/volume need not match.
            let ls = proof_rows_at(&root, &path, "ls", &[candle(DAY, 100.)], "2026-10-01T08:00:00Z");
            assert_eq!(kis_row_finality(&root, "krx", "M", &ls[0]).unwrap(), Some(true));
            merge(&permit, &root, &path, ls, "M", MergeMode::Upsert).unwrap();
            let before = fs::read(&path).unwrap();
            final_month.close = 100.6;
            let incoming = proof_rows_at(&root, &path, "kis",
                &[candle(DAY + 30 * 86400, 105.), final_month], "2026-11-02T08:00:00Z");
            let err = merge(&permit, &root, &path, incoming, "M", MergeMode::KisAfterLegacy).unwrap_err();
            assert!(err.to_string().contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
            assert_eq!(fs::read(&path).unwrap(), before, "close mismatch must commit no rows");

            final_month.close = 100.5;
            let incoming = proof_rows_at(&root, &path, "kis",
                &[candle(DAY + 30 * 86400, 105.), final_month], "2026-11-02T08:00:00Z");
            merge(&permit, &root, &path, incoming, "M", MergeMode::KisAfterLegacy).unwrap();
            let rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(rows.len(), 2, "same-bucket KIS row must be skipped");
            assert_eq!(rows[0].source, "ls");
            assert_eq!(rows[0].candle.close, 100.);
            assert_eq!(rows[1].source, "kis");
            assert_eq!(rows[1].candle.ts, DAY + 30 * 86400);
            assert!(fs::read(&path).unwrap().starts_with(&before), "LS bytes must remain unchanged");
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn p5b_f2_confirmed_kis_split_after_ls_window_is_held() {
        let root_dir = root("p5b-f2-split");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        merge(
            &permit,
            &root,
            &path,
            vec![Row::legacy(candle(DAY, 100.))],
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        let first = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY + 86400, 100.), candle(DAY + 2 * 86400, 100.)],
        );
        merge(&permit, &root, &path, first, "D", MergeMode::KisAfterLegacy).unwrap();
        let before = fs::read(&path).unwrap();
        // No LS overlap. Stage the new date first to prove the whole merge aborts.
        let split = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY + 3 * 86400, 50.), candle(DAY + 2 * 86400, 50.)],
        );
        let result = merge(&permit, &root, &path, split, "D", MergeMode::KisAfterLegacy);
        assert!(
            result.is_err(),
            "confirmed KIS split must hold, result={result:?}"
        );
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("basis_mismatch: scale mismatch — 한투 재적재(U10) 필요"));
        assert_eq!(fs::read(&path).unwrap(), before, "mixed rows must be zero");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn p5b_f2_unknown_kis_overlap_is_held_for_u10() {
        const DAY: i64 = 1792713600; // 2026-10-23; post-aftermarket evidence remains required.
        let root_dir = root("p5b-f2-unknown");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let mut old = proof_rows_at(&root, &path, "kis", &[candle(DAY, 100.)], "");
        // This is an already-protected pre-F1 observation with no time proof.
        // Do not silently reclassify old contamination under the new policy.
        let mut proof: crate::candle_provenance::Proof = serde_json::from_slice(
            &fs::read(crate::candle_provenance::path(&root, &old[0].proof_id)).unwrap()).unwrap();
        proof.schema_version = 2;
        proof.krx_finality = None;
        let encoded = serde_json::to_vec(&proof).unwrap();
        old[0].proof_id = sha(&encoded);
        fs::write(crate::candle_provenance::path(&root, &old[0].proof_id), encoded).unwrap();
        old[0].seal();
        assert_eq!(kis_row_finality(&root, "krx", "D", &old[0]).unwrap(), None);
        merge(&permit, &root, &path, old, "D", MergeMode::KisAfterLegacy).unwrap();
        let before = fs::read(&path).unwrap();
        let split = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY + 86400, 50.), candle(DAY, 50.)],
        );
        let err = merge(&permit, &root, &path, split, "D", MergeMode::KisAfterLegacy).unwrap_err();
        assert!(err
            .to_string()
            .contains("basis_mismatch: scale mismatch — 한투 재적재(U10) 필요"));
        assert_eq!(fs::read(&path).unwrap(), before, "mixed rows must be zero");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn p5b_f2_forming_kis_daily_can_become_confirmed() {
        const DAY: i64 = 1792713600; // 2026-10-23; pre-9/14 is archived under F2.
        let root_dir = root("p5b-f2-finalize");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let forming = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 100.)],
            "2026-10-23T01:00:00Z", // 10:00 KST, before settlement.
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &forming[0]).unwrap(),
            Some(false)
        );
        merge(
            &permit,
            &root,
            &path,
            forming,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        // 17:00 KST is inside the KRX after-market (16:00~20:00): still forming
        // since the 2026-10-22 decision (KRX D volume is the full day incl. after-market).
        let after_market = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 105.)],
            "2026-10-23T08:00:00Z",
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &after_market[0]).unwrap(),
            Some(false)
        );
        let confirmed = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 110.)],
            "2026-10-26T11:10:00Z", // NEXT trading day 20:10 KST (2026-10-27 decision).
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &confirmed[0]).unwrap(),
            Some(true)
        );
        merge(
            &permit,
            &root,
            &path,
            confirmed,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].candle.close, 110.);
        assert_eq!(rows[0].source, "kis");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt132_krx_index_forming_kis_daily_row_updates_to_confirmed_close() {
        const DAY: i64 = 1796774400; // 2026-12-09T00:00:00Z.
        let root_dir = root("bt132-index-finality");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/index/krx/D/001.csv");
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let forming = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5256.85)],
            "2026-12-09T05:19:47Z", // 14:19:47 KST, before settlement.
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &forming[0]).unwrap(),
            Some(false)
        );
        merge(
            &permit,
            &root,
            &path,
            forming,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let confirmed = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5260.88)],
            "2026-12-10T11:10:00Z", // 2026-12-10 20:10 KST, after settlement.
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &confirmed[0]).unwrap(),
            Some(true)
        );
        merge(
            &permit,
            &root,
            &path,
            confirmed,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].candle.close, 5260.88);
        assert_eq!(rows[0].source, "kis");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt132_krx_index_confirmed_or_unknown_kis_daily_row_still_rejects_basis_mismatch() {
        const DAY: i64 = 1796774400; // 2026-12-09T00:00:00Z.
        let root_dir = root("bt132-index-reject");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/index/krx/D/001.csv");
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let confirmed = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5260.88)],
            "2026-12-10T11:10:00Z",
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &confirmed[0]).unwrap(),
            Some(true)
        );
        merge(
            &permit,
            &root,
            &path,
            confirmed,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let before = fs::read(&path).unwrap();

        let confirmed_conflict = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5265.0)],
            "2026-12-10T11:10:00Z",
        );
        let err = merge(
            &permit,
            &root,
            &path,
            confirmed_conflict,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap_err();
        assert!(err.to_string().contains("basis_mismatch"));
        assert_eq!(fs::read(&path).unwrap(), before);

        let forming_conflict = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5256.85)],
            "2026-12-09T05:19:47Z",
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &forming_conflict[0]).unwrap(),
            Some(false)
        );
        let err = merge(
            &permit,
            &root,
            &path,
            forming_conflict,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap_err();
        assert!(err.to_string().contains("basis_mismatch"));
        assert_eq!(fs::read(&path).unwrap(), before);

        let unknown_incoming = proof_rows_at(
            &root,
            &path,
            "kis",
            &[candle(DAY, 5270.0)],
            "",
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &unknown_incoming[0]).unwrap(),
            None
        );
        let err = merge(
            &permit,
            &root,
            &path,
            unknown_incoming,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap_err();
        assert!(err.to_string().contains("basis_mismatch"));
        assert_eq!(fs::read(&path).unwrap(), before);

        let unknown_path = Path::new(&root).join("candle-store/index/krx/D/002.csv");
        let unknown_old = proof_rows_at(
            &root,
            &unknown_path,
            "kis",
            &[candle(DAY, 5200.0)],
            "",
        );
        assert_eq!(
            kis_row_finality(&root, "krx", "D", &unknown_old[0]).unwrap(),
            None
        );
        merge(
            &permit,
            &root,
            &unknown_path,
            unknown_old,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let unknown_before = fs::read(&unknown_path).unwrap();
        let incoming = proof_rows_at(
            &root,
            &unknown_path,
            "kis",
            &[candle(DAY, 5210.0)],
            "2026-12-10T11:10:00Z",
        );
        let err = merge(
            &permit,
            &root,
            &unknown_path,
            incoming,
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap_err();
        assert!(err.to_string().contains("basis_mismatch"));
        assert_eq!(fs::read(&unknown_path).unwrap(), unknown_before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn f3_skipped_period_relabels_preserve_bucket_and_index() {
        let root_dir = root("f3-period-skip");
        let root = root_dir.as_str().to_owned();
        let path = Path::new(&root).join("candle-store/krx/W/005930.csv");
        // Two different KIS labels below a later LS boundary used to remove
        // the old row, skip insertion, then panic through the stale index.
        let old = proof_rows(&root, &path, "kis", &[candle(DAY - 7*86400, 100.)]);
        let legacy = proof_rows(&root, &path, "ls", &[candle(DAY, 100.)]);
        create_parent(&path).unwrap();
        let original = old[0].encode() + &legacy[0].encode();
        fs::write(&path, &original).unwrap();
        let incoming = proof_rows(&root, &path, "kis", &[
            candle(DAY - 6*86400, 100.), candle(DAY - 5*86400, 100.)]);
        let merged = merged_rows(&root, &path, incoming, "W", MergeMode::KisAfterLegacy).unwrap();
        assert_eq!(merged, [old[0].clone(), legacy[0].clone()]);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn f1_provisional_retry_correction_and_final_protection() {
        const DAY: i64 = 1792713600; // F2 post-9/14 fixture.
        let root_dir = root("f1-observation");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let provisional = proof_rows_at(&root, &path, "kis", &[candle(DAY, 105.)], "2026-10-23T14:30:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &provisional[0]).unwrap(), Some(false));
        merge(&permit, &root, &path, provisional.clone(), "D", MergeMode::KisAfterLegacy).unwrap();
        let newer = proof_rows_at(&root, &path, "kis", &[candle(DAY, 104.)], "2026-10-23T14:31:00Z");
        merge(&permit, &root, &path, newer, "D", MergeMode::Upsert).unwrap();
        merge(&permit, &root, &path, provisional.clone(), "D", MergeMode::Upsert).unwrap();
        assert_eq!(crate::candle_csv::read(&path).unwrap()[0].candle.close, 104., "late provisional response cannot overwrite a newer observation");
        // A changed next-day value is a correction, not a basis mismatch.
        let corrected = proof_rows_at(&root, &path, "kis", &[candle(DAY, 100.)], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &corrected[0]).unwrap(), Some(true));
        merge(&permit, &root, &path, corrected, "D", MergeMode::Upsert).unwrap();
        let before = fs::read(&path).unwrap();
        // An old retry cannot undo a correction; conflicting final prices hold.
        assert!(merge(&permit, &root, &path, provisional, "D", MergeMode::KisAfterLegacy).is_err());
        let changed = proof_rows_at(&root, &path, "kis", &[candle(DAY, 90.), candle(DAY+86400, 90.)], "2026-10-27T11:10:00Z");
        assert!(merge(&permit, &root, &path, changed, "D", MergeMode::KisAfterLegacy).unwrap_err().to_string().contains("basis_mismatch"));
        assert_eq!(fs::read(&path).unwrap(), before, "partial merge commits no new rows");
        // No-trade bars need no minute history to pass the official next-day clock.
        let mut no_trade = candle(DAY, 100.); no_trade.volume = 0.;
        let rows = proof_rows_at(&root, &path, "kis", &[no_trade], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &rows[0]).unwrap(), Some(true));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn f1_regular_price_contradiction_and_changing_pages_stay_provisional() {
        const DAY: i64 = 1792713600; // F2 post-9/14 fixture.
        let root_dir = root("f1-contradiction");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let minute_path = Path::new(&root).join("candle-store/krx/1m/005930.csv");
        let minute_coordinate = coordinate(&root, &minute_path).unwrap();
        let raw = "{}";
        let page = ProviderProof { provider: "ls".into(), endpoint_tr: "t8452".into(),
            raw_response: raw.into(), response_hash: sha(raw.as_bytes()),
            response_at: "2026-10-23T08:00:00Z".into(), ..Default::default() };
        let minutes = crate::candle_provenance::attribute_with(&root, &minute_coordinate,
            &[candle(DAY, 100.), candle(DAY+23400, 100.)], "1m", vec![page]).unwrap();
        create_parent(&minute_path).unwrap();
        fs::write(&minute_path, minutes.iter().map(Row::encode).collect::<String>()).unwrap();
        let bad = proof_rows_at(&root, &path, "kis", &[candle(DAY, 105.)], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &bad[0]).unwrap(), Some(false));
        let mut wrong_low = candle(DAY, 100.); wrong_low.low = 90.;
        let bad_low = proof_rows_at(&root, &path, "kis", &[wrong_low], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &bad_low[0]).unwrap(), Some(false));
        let good = proof_rows_at(&root, &path, "kis", &[candle(DAY, 100.)], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &good[0]).unwrap(), Some(true));
        // Unreadable optional evidence holds the verdict, not the daily write.
        let saved = fs::read(&minute_path).unwrap();
        fs::write(&minute_path, format!("{DAY},broken\n")).unwrap();
        let unreadable = proof_rows_at(&root, &path, "kis", &[candle(DAY, 100.)], "2026-10-26T11:10:00Z");
        assert_eq!(kis_row_finality(&root, "krx", "D", &unreadable[0]).unwrap(), Some(false));
        fs::write(&minute_path, saved).unwrap();
        let pages = [100, 101].map(|close| {
            let raw = serde_json::json!({"output2":[{"stck_bsop_date":"20261023", "stck_oprc":"100",
                "stck_hgpr":"101", "stck_lwpr":"99", "stck_clpr":close.to_string(), "acml_vol":"100"}]}).to_string();
            ProviderProof { provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
                response_hash: sha(raw.as_bytes()), raw_response: raw,
                response_at: "2026-10-26T11:10:00Z".into(), ..Default::default() }
        });
        let changing = crate::candle_provenance::attribute_with(&root, &coordinate(&root, &path).unwrap(),
            &[candle(DAY, 100.)], "D", pages.to_vec()).unwrap();
        assert_eq!(kis_row_finality(&root, "krx", "D", &changing[0]).unwrap(), Some(false));
        // Provider labels inside the same week also share the stability check.
        let mut weekly_pages = pages.to_vec();
        for page in &mut weekly_pages { page.response_at = "2026-10-26T11:10:00Z".into(); }
        let weekly = crate::candle_provenance::attribute_with(&root, "candle-store/krx/W/005930.csv",
            &[candle(DAY-4*86400, 100.)], "W", weekly_pages).unwrap();
        assert_eq!(kis_row_finality(&root, "krx", "W", &weekly[0]).unwrap(), Some(false));
        // Removing later evidence cannot promote a persisted held observation.
        fs::remove_file(minute_path).unwrap();
        assert_eq!(kis_row_finality(&root, "krx", "D", &bad[0]).unwrap(), Some(false));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_recovery_child() {
        let Ok(root) = std::env::var("N7D_STARTUP_FIXTURE") else {
            return;
        };
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        recover_all(&root).unwrap();
    }

    fn pause_crash_child(root: &str, stage: u8) -> std::io::Result<()> {
        // Publish atomically: the parent polls this marker, so it must never
        // observe a created-but-unwritten or partial file.
        let marker = Path::new(root).join("stage-hit");
        let staged = Path::new(root).join("stage-hit.tmp");
        fs::write(&staged, stage.to_string())?;
        fs::rename(&staged, &marker)?;
        loop {
            std::thread::park();
        }
    }

    pub(super) fn first_prepare_checkpoint(wal: &Path) -> std::io::Result<()> {
        if !matches!(std::env::var("N7D_FIXTURE_STAGE").as_deref(), Ok("7")) {
            return Ok(());
        }
        let root = std::env::var("N7D_FIXTURE_ROOT").unwrap();
        let path = series(&root);
        assert_eq!(wal, wal_path(&root, &coordinate(&root, &path).unwrap()));
        // The writer is paused after writing MAGIC to a private file. A
        // concurrent reader sharing this process's owner sees the old CSV.
        std::thread::spawn(move || {
            let rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(rows[0].candle, candle(DAY, 100.0));
        })
        .join()
        .unwrap();
        pause_crash_child(&root, 7)
    }

    #[test]
    fn crash_child() {
        let Ok(root) = std::env::var("N7D_FIXTURE_ROOT") else {
            return;
        };
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let stage: u8 = std::env::var("N7D_FIXTURE_STAGE").unwrap().parse().unwrap();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(
            &root,
            &path,
            "ls",
            &[candle(DAY, 100.0), candle(DAY + 86400, 102.0)],
        );
        crate::candle_provenance::immutable(&wal_path(&root, &c).with_extension("coordinate"), &c)
            .unwrap();
        commit_steps(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            &rows,
            |hit| {
                if hit == stage {
                    pause_crash_child(&root, hit)?;
                }
                Ok(())
            },
        )
        .unwrap();
        panic!("crash fixture failed to reach stage");
    }
    fn crash(stage: u8) {
        let root_dir = root(&format!("crash-{stage}"));
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        create_parent(&path).unwrap();
        let old = format!("{DAY},100,101,99,100,100\n");
        fs::write(&path, &old).unwrap();
        drop(_ledger_owner);
        // Separate guard directory: isolated from `root` scans, unique per call,
        // and removed by `Drop` even when an assertion below panics.
        let child_log_dir = crate::test_temp::TestTempDir::new(&format!("n7d-crash-log-{stage}"));
        let child_log = child_log_dir.join("stderr.log");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "candle_wal::tests::crash_child", "--nocapture"])
            .env("N7D_FIXTURE_ROOT", &root)
            .env("N7D_FIXTURE_STAGE", stage.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::from(fs::File::create(&child_log).unwrap()))
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let marker = Path::new(&root).join("stage-hit");
        let expected = stage.to_string();
        let hit = loop {
            if fs::read_to_string(&marker).is_ok_and(|value| value == expected) {
                break true;
            }
            if child.try_wait().unwrap().is_some() || Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // Reap the child before asserting: after publishing the marker it parks
        // indefinitely, including when the parent timed out while descheduled.
        let killed = child.kill();
        let status = child.wait().unwrap();
        let child_stderr = fs::read_to_string(&child_log).unwrap_or_default();
        assert!(
            hit,
            "child did not reach stage {stage} before deadline: {status}\nchild stderr:\n{child_stderr}"
        );
        killed.unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(9));
        let wal = wal_path(&root, &coordinate(&root, &path).unwrap());
        if stage == 7 {
            assert!(!wal.exists());
            let has_magic_only = fs::read_dir(directory(&root)).unwrap().any(|entry| {
                let path = entry.unwrap().path();
                path.extension().is_some_and(|extension| extension == "tmp")
                    && fs::read(path).unwrap().as_slice() == MAGIC
            });
            assert!(has_magic_only);
        }
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        recover_all(&root).unwrap();
        if stage == 7 {
            assert_eq!(fs::read_to_string(&path).unwrap(), old);
            assert_eq!(crate::candle_csv::read(&path).unwrap()[0].candle, candle(DAY, 100.0));
            let next = candle(DAY + 86400, 102.0);
            let rows = proof_rows(&root, &path, "ls", &[next]);
            let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            assert_eq!(merge(&permit, &root, &path, rows, "D", MergeMode::Upsert).unwrap(), 2);
            assert_eq!(crate::candle_csv::read(&path).unwrap()[1].candle, next);
            assert!(is_committed(&root, &coordinate(&root, &path).unwrap()).unwrap());
        } else if stage <= 3 {
            assert_eq!(fs::read_to_string(&path).unwrap(), old);
            if stage == 3 {
                check_readable(&path).unwrap();
                let queue = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
                assert_eq!(queue.snapshot().len(), 1);
                assert!(!is_committed(&root, &coordinate(&root, &path).unwrap()).unwrap());
            }
        } else {
            let rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|r| r.source == "ls"));
            crate::candle_provenance::verify(&root, &coordinate(&root, &path).unwrap(), &rows)
                .unwrap();
            let ledger = Path::new(&root).join("candle-ingestion/series-date-ledger.json");
            let before = fs::read(&ledger).unwrap();
            recover_all(&root).unwrap();
            assert_eq!(fs::read(ledger).unwrap(), before);
            assert!(is_committed(&root, &coordinate(&root, &path).unwrap()).unwrap());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn crash_after_step_1_proof() {
        crash(1);
    }
    #[test]
    fn crash_after_step_2_csv_fsync() {
        crash(2);
    }
    #[test]
    fn b44_crash_during_first_prepare_keeps_old_csv_readable_and_allows_next_merge() {
        crash(7);
    }

    #[test]
    fn b44_legacy_recovery_preserves_ambiguous_truncated_wal() {
        let root_dir = root("ambiguous-first-frame");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let lock = crate::backfill_util::file_lock(&path);
        let _csv = lock.try_lock().unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        merge(&permit, &root, &path, rows, "D", MergeMode::Upsert).unwrap();
        let wal = wal_path(&root, &c);
        let csv = fs::read(&path).unwrap();
        OpenOptions::new().write(true).open(&wal).unwrap().set_len(MAGIC.len() as u64).unwrap();
        let error = recover_coordinate(&permit, &root, &path).unwrap_err();
        assert!(format!("{error:#}").contains("WAL has no valid frame"));
        assert_eq!(fs::read(wal).unwrap().as_slice(), MAGIC);
        assert_eq!(fs::read(&path).unwrap(), csv);
        assert!(check_readable(&path).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn crash_after_step_3_prepare_abort_requeue() {
        crash(3);
    }
    #[test]
    fn crash_after_step_4_rename_redo() {
        crash(4);
    }
    #[test]
    fn crash_after_step_5_commit_ledger_redo() {
        crash(5);
    }
    #[test]
    fn crash_after_step_6_ledger_idempotent() {
        crash(6);
    }

    #[test]
    fn torn_tail_is_truncated_but_middle_corruption_is_isolated() {
        let root_dir = root("corruption");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            rows,
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        use crate::historical_reader::{self as history, AssetClass, HistoricalKey};
        struct NoRequests;
        impl history::BackfillSink for NoRequests {
            fn submit(&self, _: history::BackfillRequest) -> Result<(), String> {
                panic!("손상 재현에서 수집 요청 금지");
            }
        }
        let key = HistoricalKey { asset: AssetClass::EquityKr, market: "krx".into(), symbol: "005930".into(), timeframe: "D".into(), physical_id: None, identity_map_revision: None };
        let cache = history::HistoricalCandleCache::new();
        let snapshot = history::HistoricalReadSnapshot::new(history::HistoricalAuthorityProof::capture(&root).unwrap());
        let cold = cache.load_required(&root, key.clone(), "uncover", None, None, &snapshot,
            || history::read_required(&root, key.clone(), None, None, &NoRequests).map_err(|e| e.to_string())).unwrap();
        assert_eq!(cold.as_ref(), &[candle(DAY, 100.0)]);
        let wal = wal_path(&root, &c);
        let original = fs::read(&wal).unwrap();
        OpenOptions::new()
            .append(true)
            .open(&wal)
            .unwrap()
            .write_all(b"NCW2\0\0")
            .unwrap();
        recover_all(&root).unwrap();
        assert_eq!(fs::read(&wal).unwrap(), original);
        let mut broken = original.clone();
        broken[12] ^= 1;
        fs::write(&wal, broken).unwrap();
        recover_all(&root).unwrap();
        assert!(!readable(&path));
        assert!(crate::candle_csv::read(&path).unwrap_err().to_string().contains("recovery_conflict"));
        assert!(history::read_required(&root, key.clone(), None, None, &NoRequests).unwrap_err().to_string().contains("recovery_"));
        assert!(cache.load_required(&root, key, "uncover", None, None, &snapshot,
            || panic!("confirmed pending must reject the warm cache")).is_err());
        let before = fs::read(&wal).unwrap();
        assert!(merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root, &path, proof_rows(&root, &path, "ls", &[candle(DAY, 101.0)]),
            "D", MergeMode::Upsert,
        ).is_err());
        assert_eq!(fs::read(&wal).unwrap(), before);
        let other = Path::new(&root).join("candle-store/krx/D/000660.csv");
        let healthy = proof_rows(&root, &other, "ls", &[candle(DAY, 100.0)]);
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &other,
            healthy,
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        assert!(readable(&other));
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn degate_marker_preserves_csv_loading_and_collection_receipt() {
        let root_dir = root("collection-isolated");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        collection_scope("collect-test".into(), async {
            merge(&crate::series_ledger_store::legacy_write(&root).unwrap(), &root, &path, rows, "D", MergeMode::Upsert)
        }).await.unwrap();
        assert!(collection_committed(&root, &path, "collect-test").unwrap());
        fs::write(marker(&path), "critical").unwrap();
        let journal = fs::read(wal_path(&root, &coordinate(&root, &path).unwrap())).unwrap();
        assert!(collection_committed(&root, &path, "collect-test").unwrap());
        assert_eq!(crate::candle_csv::read(&path).unwrap()[0].candle, candle(DAY, 100.0));
        recover_startup(&root).unwrap();
        assert_eq!(fs::read(marker(&path)).unwrap(), b"critical");
        assert_eq!(fs::read(wal_path(&root, &coordinate(&root, &path).unwrap())).unwrap(), journal);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn bt135_collection_committed_absorbs_transient_parser_busy_and_fails_closed_when_held() {
        let root_dir = root("bt135-collect");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        collection_scope("bt135".into(), async {
            merge(&crate::series_ledger_store::legacy_write(&root).unwrap(), &root, &path, rows, "D", MergeMode::Upsert)
        }).await.unwrap();
        // A root-cache miss is the only path that try-locks `h.parse`.
        // The holder thread signals "parser held" through a Barrier and then
        // waits on a Condvar flag (or its own timeout) before releasing.
        type Release = std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>;
        let hold_parser = |timeout_ms: u64| -> (Release, std::thread::JoinHandle<()>) {
            let owner = owner.clone();
            let release: Release = Default::default();
            let held = std::sync::Arc::new(std::sync::Barrier::new(2));
            let thread = std::thread::spawn({
                let (release, held) = (release.clone(), held.clone());
                move || {
                    let _parse = owner.parse.lock().unwrap();
                    held.wait();
                    let (flag, cvar) = &*release;
                    let _ = cvar
                        .wait_timeout_while(
                            flag.lock().unwrap(),
                            std::time::Duration::from_millis(timeout_ms),
                            |released| !*released,
                        )
                        .unwrap();
                }
            });
            held.wait();
            (release, thread)
        };
        // (a) transient occupancy shorter than the backoff is absorbed.
        *owner.root_cache.lock().unwrap() = None;
        let (_release, thread) = hold_parser(15);
        assert!(collection_committed(&root, &path, "bt135").unwrap());
        thread.join().unwrap();
        // (b) occupancy beyond the whole backoff still fails closed, finitely.
        *owner.root_cache.lock().unwrap() = None;
        let (release, thread) = hold_parser(10_000);
        let started = std::time::Instant::now();
        let error = collection_committed(&root, &path, "bt135").unwrap_err();
        let waited = started.elapsed();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        assert_eq!(error.to_string(), "GenerationBusy: parser occupied", "{error:#}");
        assert!(is_generation_busy(&error) && !format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(waited >= std::time::Duration::from_millis(70), "{waited:?}");
        assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn bt140_is_committed_absorbs_transient_busy_and_propagates_held_busy_and_io_errors() {
        let root_dir = root("bt140-is-committed");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        let us_path = Path::new(&root).join("candle-store/us/D/005930.csv");
        let us_c = coordinate(&root, &us_path).unwrap();
        let rows = proof_rows(&root, &us_path, "ls", &[candle(DAY, 100.0)]);
        collection_scope("bt140".into(), async {
            merge(
                &crate::series_ledger_store::legacy_write(&root).unwrap(),
                &root,
                &us_path,
                rows,
                "D",
                MergeMode::Upsert,
            )
        })
        .await
        .unwrap();
        // Same Barrier + Condvar hold as bt135: the holder signals occupancy
        // and waits for an explicit release (or its own timeout).
        type Release = std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>;
        let hold_parser = |timeout_ms: u64| -> (Release, std::thread::JoinHandle<()>) {
            let owner = owner.clone();
            let release: Release = Default::default();
            let held = std::sync::Arc::new(std::sync::Barrier::new(2));
            let thread = std::thread::spawn({
                let (release, held) = (release.clone(), held.clone());
                move || {
                    let _parse = owner.parse.lock().unwrap();
                    held.wait();
                    let (flag, cvar) = &*release;
                    let _ = cvar
                        .wait_timeout_while(
                            flag.lock().unwrap(),
                            std::time::Duration::from_millis(timeout_ms),
                            |released| !*released,
                        )
                        .unwrap();
                }
            });
            held.wait();
            (release, thread)
        };
        // (a) transient occupancy shorter than the backoff is absorbed.
        *owner.root_cache.lock().unwrap() = None;
        let (_release, thread) = hold_parser(15);
        assert!(is_committed(&root, &us_c).unwrap());
        thread.join().unwrap();
        // (b) occupancy beyond the whole backoff fails closed, finitely.
        *owner.root_cache.lock().unwrap() = None;
        let (release, thread) = hold_parser(10_000);
        let started = Instant::now();
        let error = is_committed(&root, &us_c).unwrap_err();
        let waited = started.elapsed();
        assert_eq!(error.to_string(), "GenerationBusy: parser occupied", "{error:#}");
        assert!(is_generation_busy(&error), "{error:#}");
        assert!(waited >= std::time::Duration::from_millis(70), "{waited:?}");
        assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");
        // (c) the production caller propagates the same busy error instead of
        // misclassifying it as an uncommitted target while the parser is held.
        *owner.root_cache.lock().unwrap() = None;
        let caller_error = crate::us_candle_store::committed_target_proofs(
            &root,
            "D",
            "005930",
            "2026-09-01",
        )
        .unwrap_err();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        assert!(is_generation_busy(&caller_error), "{caller_error:#}");
        assert!(
            !format!("{caller_error:#}").contains("target WAL not committed/applied"),
            "{caller_error:#}"
        );
        // (d) absent owner/WAL is Ok(false); unreadable legacy WAL is an error.
        let unregistered = crate::test_temp::TestTempDir::new("n7d-bt140-unregistered");
        assert!(!is_committed(
            unregistered.as_str(),
            "candle-store/krx/D/005930.csv"
        )
        .unwrap());
        let missing = "candle-store/krx/D/000660.csv";
        assert!(!is_committed(&root, missing).unwrap());
        let wal_dir = wal_path(&root, missing);
        fs::create_dir_all(&wal_dir).unwrap();
        let io_error = is_committed(&root, missing).unwrap_err();
        assert!(
            io_error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() != std::io::ErrorKind::NotFound),
            "{io_error:#}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt142_normal_row_settlement_and_check_commit_readable_retry_transient_busy_and_preserve_held_busy() {
        type Release = std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>;
        let hold_parser = |owner: &std::sync::Arc<StoreHandle>,
                           timeout_ms: u64|
         -> (Release, std::thread::JoinHandle<()>) {
            let owner = owner.clone();
            let release: Release = Default::default();
            let held = std::sync::Arc::new(std::sync::Barrier::new(2));
            let thread = std::thread::spawn({
                let (release, held) = (release.clone(), held.clone());
                move || {
                    let _parse = owner.parse.lock().unwrap();
                    held.wait();
                    let (flag, cvar) = &*release;
                    let _ = cvar
                        .wait_timeout_while(
                            flag.lock().unwrap(),
                            std::time::Duration::from_millis(timeout_ms),
                            |released| !*released,
                        )
                        .unwrap();
                }
            });
            held.wait();
            (release, thread)
        };

        // check_commit_readable: root cache warm, page cache cold -> metadata
        // entry decode retries transient busy and preserves held busy.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let missing = Path::new(&root).join("candle-store/krx/D/005930.csv");
        drop(owner.try_read_view().unwrap());
        *owner.page_cache.lock().unwrap() =
            crate::series_ledger_store::reader::DecodeCache::new();
        let (_release, thread) = hold_parser(&owner, 15);
        assert!(check_commit_readable(&missing).is_ok());
        thread.join().unwrap();

        *owner.page_cache.lock().unwrap() =
            crate::series_ledger_store::reader::DecodeCache::new();
        let (release, thread) = hold_parser(&owner, 10_000);
        let started = Instant::now();
        let error = check_commit_readable(&missing).unwrap_err();
        let waited = started.elapsed();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        assert!(is_generation_busy(&error), "{error:#}");
        assert!(!format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(waited >= std::time::Duration::from_millis(70), "{waited:?}");
        assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");

        // normal_row_settlement: cold root view retries transient parser busy,
        // and held busy surfaces as GenerationBusy, not recovery_conflict.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        let proof = rows[0].proof_id.clone();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }

        *owner.root_cache.lock().unwrap() = None;
        let (_release, thread) = hold_parser(&owner, 15);
        let settled = normal_row_settlement(&root, &path, &proof);
        thread.join().unwrap();
        assert!(
            matches!(settled, Ok(Some(_))),
            "transient parser busy must settle: {settled:?}"
        );

        *owner.root_cache.lock().unwrap() = None;
        let (release, thread) = hold_parser(&owner, 10_000);
        let started = Instant::now();
        let error = normal_row_settlement(&root, &path, &proof).unwrap_err();
        let waited = started.elapsed();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        assert!(is_generation_busy(&error), "{error:#}");
        assert!(!format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(waited >= std::time::Duration::from_millis(70), "{waited:?}");
        assert!(waited < std::time::Duration::from_secs(5), "{waited:?}");
    }

    #[test]
    fn bt135_pre_commit_wrapped_generation_busy_is_recognized() {
        let busy: Result<()> = Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied").into());
        let wrapped = tag_pre_commit_busy(busy).unwrap_err();
        assert!(wrapped.downcast_ref::<PreCommitGenerationBusy>().is_some());
        assert!(crate::candle_store::common_engine::is_generation_busy_error(&wrapped));
        let classified = crate::candle_store::classify_attempt_error(crate::candle_store::UpdateProvider::Kis, wrapped);
        assert_eq!(classified.kind, crate::candle_store::UpdateErrorKind::GenerationBusy);
        assert_eq!(classified.error_class, "generation_busy");
        let other: anyhow::Error = StoreError::new(ErrorKind::InvalidFormat, "x").into();
        assert!(!crate::candle_store::common_engine::is_generation_busy_error(&other));
    }

    #[test]
    fn foreign_canonical_or_missing_evidence_is_recovery_conflict() {
        for damage in ["canonical", "proof", "raw"] {
            let root_dir = root(damage);
            let root = root_dir.as_str().to_owned();
            let _ledger_owner = crate::series_ledger_store::test_owner(&root);
            let path = series(&root);
            let c = coordinate(&root, &path).unwrap();
            let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
            let id = rows[0].proof_id.clone();
            merge(
                &crate::series_ledger_store::legacy_write(&root).unwrap(),
                &root,
                &path,
                rows,
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
            match damage {
                "canonical" => fs::write(&path, b"foreign bytes").unwrap(),
                "proof" => fs::remove_file(crate::candle_provenance::path(&root, &id)).unwrap(),
                _ => {
                    let raw = Path::new(&root).join("candle-ingestion/provider-raw");
                    fs::remove_dir_all(raw).unwrap();
                }
            }
            recover_all(&root).unwrap();
            if damage == "canonical" {
                assert!(!readable(&path));
                assert!(crate::candle_csv::read(&path).is_err());
            } else {
                assert_eq!(crate::candle_csv::read(&path).unwrap()[0].candle, candle(DAY, 100.0));
            }
            if damage == "canonical" {
                assert!(fs::read_to_string(marker(&path)).unwrap().contains("critical"));
            }
            let recovery = recover_coordinate(
                &crate::series_ledger_store::legacy_write(&root).unwrap(), &root, &path,
            );
            if damage == "canonical" {
                assert!(recovery.is_err());
            } else {
                recovery.unwrap();
                let next = proof_rows(&root, &path, "ls", &[candle(DAY + 86400, 101.0)]);
                let next_proof = next[0].proof_id.clone();
                merge(&crate::series_ledger_store::legacy_write(&root).unwrap(), &root, &path, next, "D", MergeMode::Upsert).unwrap();
                assert_eq!(crate::candle_csv::read(&path).unwrap().iter().map(|r| r.candle).collect::<Vec<_>>(),
                    vec![candle(DAY, 100.0), candle(DAY + 86400, 101.0)]);
                if damage == "proof" {
                    // Missing first proof must not hide a later raw checksum defect.
                    let proof: serde_json::Value = serde_json::from_slice(&fs::read(crate::candle_provenance::path(&root, &next_proof)).unwrap()).unwrap();
                    let incoming = proof_rows(&root, &path, "ls", &[candle(DAY + 2 * 86400, 102.0)]);
                    fs::write(Path::new(&root).join(proof["provider_proofs"][0]["raw_response_ref"].as_str().unwrap()), b"changed").unwrap();
                    let before = fs::read(wal_path(&root, &c)).unwrap();
                    assert!(merge(&crate::series_ledger_store::legacy_write(&root).unwrap(), &root, &path, incoming, "D", MergeMode::Upsert).is_err());
                    assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), before);
                }
            }
            assert!(!c.is_empty());
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn kis_only_fills_ls_gaps_and_ls_recovers_with_a_new_transaction() {
        let root_dir = root("source-priority");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let ls = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        let original = ls[0].clone();
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            ls,
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        let kis = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY, 100.0), candle(DAY + 86400, 101.0)],
        );
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            kis,
            "D",
            MergeMode::MissingOnly,
        )
        .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows[0], original);
        assert_eq!(rows[1].source, "kis");
        let before = fs::read(&path).unwrap();
        let mismatch = proof_rows(&root, &path, "kis", &[candle(DAY, 200.0)]);
        assert!(merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            mismatch,
            "D",
            MergeMode::MissingOnly
        )
        .unwrap_err()
        .to_string()
        .contains("basis_mismatch"));
        assert_eq!(fs::read(&path).unwrap(), before);
        let recovered = proof_rows(&root, &path, "ls", &[candle(DAY + 86400, 102.0)]);
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            recovered,
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        assert!(crate::candle_csv::read(&path)
            .unwrap()
            .iter()
            .all(|r| r.source == "ls"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn legacy_rows_are_readable_and_processing_is_complete() {
        let root_dir = root("legacy");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            vec![Row::legacy(candle(DAY, 100.0))],
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        let line = fs::read_to_string(&path).unwrap();
        assert_eq!(line.trim().split(',').count(), 10);
        let ledger =
            fs::read_to_string(Path::new(&root).join("candle-ingestion/series-date-ledger.json"))
                .unwrap();
        let ledger: crate::data_integrity_ledger::SeriesDateLedger = serde_json::from_str(&ledger).unwrap();
        assert_eq!(ledger.series[0].dates[0].state, crate::data_integrity_ledger::SeriesDateState::Complete);
        assert_eq!(crate::candle_csv::read(&path).unwrap()[0].source, "legacy_unattributed");
        let kis = proof_rows(&root, &path, "kis", &[candle(DAY + 86400, 101.0)]);
        assert!(merge(
            &crate::series_ledger_store::legacy_write(&root).unwrap(),
            &root,
            &path,
            kis,
            "D",
            MergeMode::MissingOnly
        )
        .unwrap_err()
        .to_string()
        .contains("basis_mismatch"));
        fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn concurrent_writers_preserve_both_rows() {
        let root_dir = root("writers");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let left = [candle(DAY, 100.0)];
        let right = [candle(DAY + 86400, 101.0)];
        let (a, b) = tokio::join!(
            crate::candle_store::merge_write(&root, "krx", "D", "005930", &left),
            crate::candle_store::merge_write(&root, "krx", "D", "005930", &right)
        );
        a.unwrap();
        b.unwrap();
        assert_eq!(crate::candle_csv::read(&series(&root)).unwrap().len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn b33b_s2a_longest_87b_security_key_wal_round_trip() {
        use crate::us_ticker_identity::coords;
        use crate::us_ticker_identity::identity_map::IdentityRecord;
        use crate::us_ticker_identity::{IdentityMapStore, UsSecurityKey};

        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let key = UsSecurityKey::issue(
            &"-".repeat(16),
            "NAS",
            Some("0001432353"),
            Some("S000061717"),
            None,
            1,
        )
        .unwrap();
        assert_eq!(key.as_str().len(), 87);
        coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        let record = IdentityRecord::new(
            &"-".repeat(16),
            "NAS",
            Some("0001432353"),
            Some("S000061717"),
            None,
            1,
        )
        .unwrap();
        assert_eq!(record.security_key(), &key);
        IdentityMapStore::new(&coords::identity_dir(&root))
            .register(record)
            .unwrap();

        let path = coords::by_id_csv_path(&root, "D", &key).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        let c = coordinate(&root, &path).unwrap();
        assert_eq!(
            c,
            format!("candle-store/us/by-id/D/{}.csv", key.as_str())
        );
        // Crash fixture through the real writer: PREPARE/rename/COMMIT cross
        // the durable boundary, then the dedicated post-commit hook fails
        // before physical-v2 publication/APPLIED. The shared COMMIT_FAULT
        // keeps its original pre-frame meaning for existing consumers.
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            AFTER_COMMIT_FAULT.with(|slot| {
                *slot.borrow_mut() = Some((
                    PathBuf::from(&root),
                    StoreError::new(
                        crate::series_ledger_store::ErrorKind::StorageUnavailable,
                        "B#33(b) 2A injected post-commit interruption",
                    ),
                ))
            });
            let error = commit_new(&permit, &root, &path, &rows).unwrap_err();
            assert!(format!("{error:#}").contains("projection failed"));
        }
        // The durable COMMIT frame exists; physical-v2 still has no entry.
        let (records, _) = decode_records(&fs::read(wal_path(&root, &c)).unwrap()).unwrap();
        assert!(records
            .iter()
            .any(|record| matches!(record, Record::Prepare { .. })));
        assert!(records
            .iter()
            .any(|record| matches!(record, Record::Commit { .. })));
        assert!(!records
            .iter()
            .any(|record| matches!(record, Record::Applied { .. })));
        assert!(owner.try_read_view().unwrap().coordinate(&c).is_err());

        crate::candle_wal::recover_all(&root).unwrap();

        let stored = crate::candle_csv::read(&path).unwrap();
        assert_eq!(stored.len(), 1);
        crate::candle_provenance::verify(&root, &c, &rows).unwrap();
        let view = owner.try_read_view().unwrap();
        let entry = view.coordinate(&c).unwrap();
        assert_eq!(entry.envelope.logical.symbol, key.as_str());
        assert_eq!(entry.envelope.logical.timeframe, "D");
        assert_eq!(entry.envelope.logical.dates[0].trading_date, "20260901");
        assert_eq!(entry.envelope.logical.dates[0].observed_rows, 1);
        drop(view);
        drop(owner);
        let _restart = crate::series_ledger_store::test_recover_physical_store(&root);
        assert_eq!(crate::candle_csv::read(&path).unwrap(), stored);
    }

    #[test]
    fn boot_fast_startup_opens_only_wal_coordinates() {
        use crate::boot_recovery_metrics::{Capture, Source};
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/000111.csv");
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        let capture = Capture::start(false);
        crate::candle_wal::recover_startup(&root).unwrap();
        let counts = capture.counts();
        for source in [Source::Csv, Source::Proof, Source::Raw] {
            assert_eq!(counts.bytes[source as usize], 0, "{source:?} opened at startup");
        }
        for source in [Source::Wal, Source::Descriptor, Source::Settled, Source::Metadata] {
            assert!(counts.bytes[source as usize] > 0, "{source:?} not read");
        }
    }


    #[test]
    fn startup_recovery_stops_cleanly_between_coordinates_on_shutdown() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/000113.csv");
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        crate::candle_store::collection_gate::begin_shutdown(&root);
        let error = crate::candle_wal::recover_startup(&root).unwrap_err();
        assert!(error.is::<crate::candle_store::collection_gate::ShuttingDown>(), "{error:#}");
        // An interrupted scan is not a recovery failure: no startup write latch.
        assert_eq!(owner.audit_recovery_snapshot().unwrap().0, None);
    }

    fn b48_write_us_layout(root: &str) {
        let path = Path::new(root).join("candle-store/us/.layout-marker.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version":1,"layout_marker":"us_by_id_v1",
                "active_generation":"generation-test"
            }))
            .unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn b48_physical_v2_unrelated_recovery_marker_is_refused() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/000112.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let marker_path = b48_marker_reason(&root, &c);
        let marker = serde_json::to_vec(&serde_json::json!({
            "coordinate":c,"error_class":"other","reason":"not #44"
        }))
        .unwrap();
        fs::write(&marker_path, &marker).unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert_eq!(fs::read(&marker_path).unwrap(), marker);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());
        assert!(owner.projection_pending(&c));
    }

    #[test]
    fn b48_prepare_period_reset_cleans_w_wal_and_skips_d() {
        let root_dir = root("b48-period-reset-wal");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        for (period, symbol, expected_clean) in [("W", "005930", true), ("D", "000123", false)] {
            let path = Path::new(&root).join(format!("candle-store/krx/{period}/{symbol}.csv"));
            let c = coordinate(&root, &path).unwrap();
            let line = b48_six_col_line(&candle(DAY, 100.0));
            b48_write_csv(&root, &c, &line);
            let (date, rows, hash) = b48_aggregate(&root, &c, &line);
            b48_write_ledger(
                &root,
                vec![b48_series(
                    &c,
                    vec![b48_date(&date, rows, &hash, "canonical_rows")],
                )],
            );
            b48_inject_wal(&root, &c, MAGIC);
            let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            let result = prepare_period_reset(&root, &c, &permit);
            if expected_clean {
                result.unwrap();
                assert!(!wal_path(&root, &c).exists(), "{period} WAL remains");
                assert!(b48_archive_dir(&root, &c, MAGIC).exists(), "{period} archive");
            } else {
                assert!(result.is_err(), "D must not be auto-cleaned");
                assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
                assert!(!b48_archive_dir(&root, &c, MAGIC).exists());
            }
        }
    }

    #[test]
    fn b48_physical_v2_wal_commit_proof_kind_refused() {
        let root_dir = root("b48-v2-wal-commit");
        let root = root_dir.as_str().to_owned();
        let path = Path::new(&root).join("candle-store/krx/D/000124.csv");
        let c = coordinate(&root, &path).unwrap();
        let line = b48_six_col_line(&candle(DAY, 100.0));
        b48_write_csv(&root, &c, &line);
        let (date, rows, hash) = b48_aggregate(&root, &c, &line);
        let ledger = crate::data_integrity_ledger::SeriesDateLedger {
            schema_version: 1,
            reconciled_at: "2026-09-06T00:00:00Z".into(),
            window_start: "20260901".into(),
            window_end: "20261231".into(),
            scan_complete: true,
            stats: b48_scan_stats(),
            series: vec![b48_series(
                &c,
                vec![b48_date(&date, rows, &hash, "wal_commit")],
            )],
        };
        let owner = crate::series_ledger_store::test_owner(&root);
        crate::series_ledger_store::test_materialize_physical(Path::new(&root), &ledger);
        b48_strip_projection_receipt(&owner, &root, &c);
        b48_inject_wal(&root, &c, MAGIC);
        let csv_before = fs::read(&path).unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert_eq!(fs::read(&path).unwrap(), csv_before);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());
        assert!(owner.projection_pending(&c));
    }

    #[test]
    fn b48_by_id_layout_refuses_conflict_unregistered_and_non_by_id() {
        use crate::us_ticker_identity::coords::{self, identity_dir};
        use crate::us_ticker_identity::identity_map::{ConflictState, IdentityMap, IdentityMapStore};
        use crate::us_ticker_identity::UsSecurityKey;

        // Unknown key under ByIdV1.
        let root_dir = root("b48-us-unregistered");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        b48_write_us_layout(&root);
        IdentityMapStore::new(&identity_dir(&root))
            .initialize_from_registry()
            .unwrap();
        let unregistered = UsSecurityKey::issue("ABCD", "NAS", None, None, None, 1).unwrap();
        let path = coords::by_id_csv_path(&root, "D", &unregistered).unwrap();
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());

        // Registered key with a conflict state.
        let root_dir = self::root("b48-us-conflict");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        b48_write_us_layout(&root);
        let seeded = IdentityMapStore::new(&identity_dir(&root))
            .initialize_from_registry()
            .unwrap();
        let mut record = seeded.records()[0].clone();
        record.conflict_state = ConflictState::OverlappingAliasConflict;
        let map_bytes = serde_json::to_vec(&IdentityMap::test_map(vec![record.clone()])).unwrap();
        let map_path = identity_dir(&root).join("identity-map.json");
        fs::create_dir_all(map_path.parent().unwrap()).unwrap();
        fs::write(&map_path, map_bytes).unwrap();
        let path = coords::by_id_csv_path(&root, "D", record.security_key()).unwrap();
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());

        // Legacy-shaped US path while the layout marker says ByIdV1.
        let root_dir = self::root("b48-us-non-by-id");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        b48_write_us_layout(&root);
        let path = Path::new(&root).join("candle-store/us/D/ABCD.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());
    }

    #[test]
    fn b48_legacy_series_subset_reversed_key_and_cap() {
        // Reversed key order: `dates` appears before `store_ref` in the JSON.
        let root_dir = root("b48-subset-reversed");
        let root = root_dir.as_str().to_owned();
        let c = "candle-store/krx/D/005930.csv";
        let entry = b48_date("20260901", 1, &"a".repeat(64), "canonical_rows");
        let body = format!(
            r#"{{"schema_version":1,"reconciled_at":"2026-09-06T00:00:00Z","window_start":"20260901","window_end":"20261231","scan_complete":true,"stats":{},"series":[{{"asset":"equity_kr","market":"kr","venue":"krx","symbol":"005930","timeframe":"D","eligibility":{},"dates":[{}],"store_ref":"{}"}}]}}"#,
            serde_json::to_string(&b48_scan_stats()).unwrap(),
            serde_json::to_string(&b48_eligibility()).unwrap(),
            serde_json::to_string(&entry).unwrap(),
            c,
        );
        assert!(body.find("\"dates\"").unwrap() < body.find("\"store_ref\"").unwrap());
        let ledger_path = Path::new(&root).join("candle-ingestion/series-date-ledger.json");
        fs::create_dir_all(ledger_path.parent().unwrap()).unwrap();
        fs::write(&ledger_path, body).unwrap();
        let owner = crate::series_ledger_store::test_owner(&root);
        let view = owner.try_read_view().unwrap();
        let targets: BTreeSet<String> = std::iter::once(c.to_owned()).collect();
        let subset = view.legacy_series_subset(&targets).unwrap();
        assert_eq!(subset.get(c).unwrap().dates.len(), 1);
        assert_eq!(subset.get(c).unwrap().store_ref, c);

        // A single series beyond max_coordinate_bytes is refused.
        let root_dir = self::root("b48-subset-cap");
        let root = root_dir.as_str().to_owned();
        let c = "candle-store/krx/D/005931.csv";
        let dates: Vec<_> = (0..40)
            .map(|i| b48_date(&format!("202601{:02}", (i % 28) + 1), 1, &"b".repeat(64), "canonical_rows"))
            .collect();
        b48_write_ledger(&root, vec![b48_series(c, dates)]);
        let mut caps = crate::series_ledger_store::Caps::default();
        caps.max_coordinate_bytes = 1024;
        let owner = crate::series_ledger_store::StoreHandle::open_owner(
            Path::new(&root),
            &caps,
            std::sync::Arc::new(|coordinate: &str| {
                crate::data_integrity_ledger::series_identity_for_store_ref(coordinate)
            }),
        )
        .unwrap();
        let view = owner.try_read_view().unwrap();
        let targets: BTreeSet<String> = std::iter::once(c.to_owned()).collect();
        let error = view.legacy_series_subset(&targets).unwrap_err();
        assert_eq!(error.kind, crate::series_ledger_store::ErrorKind::CapacityExceeded);
    }

    // ---- B#48 empty-first-PREPARE WAL cleanup regressions ----

    fn b48_scan_stats() -> crate::data_integrity_ledger::SeriesScanStats {
        use crate::data_integrity_ledger::{ReconcileLimits, SeriesScanStats};
        SeriesScanStats {
            files_discovered: 0,
            series_scanned: 0,
            bytes_read: 0,
            entries_written: 0,
            limits: ReconcileLimits {
                max_series: 100_000,
                max_bytes: 1 << 30,
                max_entries: 1_000_000,
                max_wall_seconds: 600,
            },
        }
    }

    fn b48_eligibility() -> crate::data_integrity_ledger::EligibilityEvidence {
        use crate::data_integrity_ledger::EligibilityEvidence;
        EligibilityEvidence {
            listing_start_date: None,
            listing_start_proof: String::new(),
            listing_end_date: None,
            listing_end_proof: String::new(),
            eligibility_start_date: "20200101".into(),
            eligibility_start_proof: String::new(),
            eligibility_end_date: None,
            eligibility_end_proof: String::new(),
        }
    }

    fn b48_series(
        c: &str,
        dates: Vec<crate::data_integrity_ledger::SeriesDateEntry>,
    ) -> crate::data_integrity_ledger::SeriesLedgerSeries {
        let parts: Vec<&str> = c.split('/').collect();
        let (asset, market, venue, timeframe) = match parts.as_slice() {
            ["candle-store", "krx", tf, _] => ("equity_kr", "kr", "krx", *tf),
            ["candle-store", "nxt", tf, _] => ("equity_kr", "kr", "nxt", *tf),
            ["candle-store", "us", tf, _] => ("equity_us", "us", "regular", *tf),
            _ => ("equity_kr", "kr", "krx", "D"),
        };
        crate::data_integrity_ledger::SeriesLedgerSeries {
            asset: asset.into(),
            market: market.into(),
            venue: venue.into(),
            symbol: parts
                .last()
                .unwrap_or(&"UNKNOWN.csv")
                .trim_end_matches(".csv")
                .to_owned(),
            timeframe: timeframe.into(),
            eligibility: b48_eligibility(),
            store_ref: c.into(),
            dates,
        }
    }

    fn b48_date(
        date: &str,
        rows: usize,
        hash: &str,
        proof_kind: &str,
    ) -> crate::data_integrity_ledger::SeriesDateEntry {
        use crate::data_integrity_ledger::{SeriesDateEntry, SeriesDateState};
        SeriesDateEntry {
            provider_bad_rows: vec![],
            trading_date: date.into(),
            state: SeriesDateState::Retry,
            expected: true,
            attempt_count: 0,
            next_retry_at: None,
            last_error_class: Some("recovery_conflict".into()),
            proof_id: "a".repeat(64),
            request_hash: String::new(),
            calendar_proof_id: String::new(),
            observed_rows: rows,
            observed_rows_hash: hash.into(),
            proof_kind: proof_kind.into(),
        }
    }

    fn b48_write_ledger(root: &str, series: Vec<crate::data_integrity_ledger::SeriesLedgerSeries>) {
        let ledger = crate::data_integrity_ledger::SeriesDateLedger {
            schema_version: 1,
            reconciled_at: "2026-09-06T00:00:00Z".into(),
            window_start: "20260901".into(),
            window_end: "20261231".into(),
            scan_complete: true,
            stats: b48_scan_stats(),
            series,
        };
        let path = Path::new(root).join("candle-ingestion/series-date-ledger.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    }

    fn b48_six_col_line(c: &Candle) -> String {
        format!("{},{},{},{},{},{}\n", c.ts, c.open, c.high, c.low, c.close, c.volume)
    }

    fn b48_aggregate(root: &str, c: &str, line: &str) -> (String, usize, String) {
        let mut aggregate =
            crate::data_integrity_ledger::SixColumnCsvDates::for_store_ref(root, c).unwrap();
        aggregate.push(line.trim_end_matches('\n')).unwrap();
        let dates = aggregate.finish();
        assert_eq!(dates.len(), 1);
        let (date, (rows, hash)) = dates.into_iter().next().unwrap();
        (date, rows, hash)
    }

    fn b48_write_csv(root: &str, c: &str, body: &str) {
        let path = Path::new(root).join(c);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
    }

    fn b48_inject_wal(root: &str, c: &str, bytes: &[u8]) {
        let wal = wal_path(root, c);
        fs::create_dir_all(wal.parent().unwrap()).unwrap();
        fs::write(&wal, bytes).unwrap();
        fs::write(wal.with_extension("coordinate"), c).unwrap();
    }

    fn b48_marker_reason(root: &str, c: &str) -> PathBuf {
        let path = Path::new(root).join(c);
        marker(&path)
    }

    fn b48_archive_dir(root: &str, c: &str, bytes: &[u8]) -> PathBuf {
        Path::new(root)
            .join("candle-ingestion/wal-quarantine/empty-first-prepare")
            .join(format!("{}-{}", sha(c.as_bytes()), sha(bytes)))
    }

    fn b48_header(frame_len: u32) -> Vec<u8> {
        let mut header = [0u8; HEADER];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&frame_len.to_be_bytes());
        header.to_vec()
    }

    fn b48_torn_60() -> Vec<u8> {
        let mut bytes = b48_header(60);
        bytes.extend_from_slice(br#"{"kind":"PREPARE","#);
        bytes.extend_from_slice(&[0xff, 0xfe]);
        bytes
    }

    fn b48_strip_projection_receipt(owner: &std::sync::Arc<StoreHandle>, root: &str, c: &str) {
        let view = owner.try_read_view().unwrap();
        let entry = view.metadata_entry(c).unwrap().unwrap();
        drop(view);
        let caps = crate::series_ledger_store::Caps::default();
        let path = Path::new(root)
            .join(crate::series_ledger_store::paths::NAMESPACE)
            .join(&entry.payload_ref);
        let bytes = fs::read(&path).unwrap();
        let (mut envelope, _) =
            crate::series_ledger_store::format::decode_coordinate(&bytes, &caps).unwrap();
        envelope.projection_receipt = None;
        fs::write(
            &path,
            crate::series_ledger_store::format::encode(&envelope).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn b48_physical_v2_brand_new_torn_first_prepare_auto_archives_and_recovers() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let shapes: Vec<(&str, Vec<u8>)> = vec![
            ("0B", vec![]),
            ("2B", b"NC".to_vec()),
            ("4B", MAGIC.to_vec()),
            ("40B", b48_header(60)),
            ("60B", b48_torn_60()),
        ];
        let mut targets = Vec::new();
        for (index, (name, bytes)) in shapes.iter().enumerate() {
            let path = Path::new(&root).join(format!("candle-store/krx/D/{:06}.csv", index + 1));
            let c = coordinate(&root, &path).unwrap();
            b48_inject_wal(&root, &c, bytes);
            targets.push((name.to_string(), c, bytes.clone(), path));
        }
        crate::candle_wal::recover_startup(&root).unwrap();
        for (name, c, bytes, path) in &targets {
            assert!(!wal_path(&root, c).exists(), "{name} WAL remains");
            let bundle = b48_archive_dir(&root, c, bytes);
            assert_eq!(fs::read(bundle.join("original.wal")).unwrap(), *bytes, "{name}");
            assert!(bundle.join("receipt.json").exists(), "{name} receipt");
            assert!(!owner.projection_pending(c), "{name} pending");
            let rows = proof_rows(&root, path, "ls", &[candle(DAY, 100.)]);
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, path, &rows).unwrap();
            assert!(owner.try_read_view().unwrap().coordinate(c).unwrap().envelope.projection_receipt.is_some());
        }
    }

    #[test]
    fn b48_reconcile_six_col_csv_and_prior_b44_marker_auto_archives_and_unblocks() {
        // Legacy: six-column reconcile image, prior #44 marker, W reset support.
        let root_dir = root("b48-legacy-w");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/W/005930.csv");
        let c = coordinate(&root, &path).unwrap();
        let line = b48_six_col_line(&candle(DAY, 100.0));
        b48_write_csv(&root, &c, &line);
        let (date, rows, hash) = b48_aggregate(&root, &c, &line);
        b48_write_ledger(
            &root,
            vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])],
        );
        let wal_bytes = b48_header(60);
        b48_inject_wal(&root, &c, &wal_bytes);
        let marker_path = b48_marker_reason(&root, &c);
        fs::write(
            &marker_path,
            serde_json::to_vec(&serde_json::json!({
                "coordinate":c,"error_class":"recovery_conflict",
                "severity":"critical","reason":"WAL has no valid frame"
            }))
            .unwrap(),
        )
        .unwrap();
        let csv_before = fs::read(&path).unwrap();
        let ledger_before =
            fs::read(Path::new(&root).join("candle-ingestion/series-date-ledger.json")).unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert!(!wal_path(&root, &c).exists());
        assert!(!marker_path.exists());
        assert_eq!(fs::read(&path).unwrap(), csv_before);
        assert_eq!(
            fs::read(Path::new(&root).join("candle-ingestion/series-date-ledger.json")).unwrap(),
            ledger_before,
            "ledger must not be promoted to Complete"
        );
        assert!(b48_archive_dir(&root, &c, &wal_bytes).join("original.recovery-conflict").exists());
        let handle = StoreHandle::for_registered_root(Path::new(&root)).unwrap();
        assert!(!handle.projection_pending(&c));
        let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
        prepare_period_reset(&root, &c, &permit).unwrap();

        // physical-v2: six-column reconcile image with no projection receipt.
        let root_dir = self::root("b48-new-w");
        let root = root_dir.as_str().to_owned();
        let path = Path::new(&root).join("candle-store/krx/W/005930.csv");
        let c = coordinate(&root, &path).unwrap();
        let line = b48_six_col_line(&candle(DAY + 7 * 86400, 100.0));
        b48_write_csv(&root, &c, &line);
        let (date, rows, hash) = b48_aggregate(&root, &c, &line);
        let ledger = crate::data_integrity_ledger::SeriesDateLedger {
            schema_version: 1,
            reconciled_at: "2026-09-06T00:00:00Z".into(),
            window_start: "20260901".into(),
            window_end: "20261231".into(),
            scan_complete: true,
            stats: b48_scan_stats(),
            series: vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])],
        };
        let owner = crate::series_ledger_store::test_owner(&root);
        crate::series_ledger_store::test_materialize_physical(Path::new(&root), &ledger);
        b48_strip_projection_receipt(&owner, &root, &c);
        let wal_bytes = b48_header(60);
        b48_inject_wal(&root, &c, &wal_bytes);
        let csv_before = fs::read(&path).unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert!(!wal_path(&root, &c).exists());
        assert_eq!(fs::read(&path).unwrap(), csv_before);
        assert!(owner
            .try_read_view()
            .unwrap()
            .coordinate(&c)
            .unwrap()
            .envelope
            .projection_receipt
            .is_none());
        let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
        prepare_period_reset(&root, &c, &permit).unwrap();
    }

    #[test]
    fn b48_crash_between_marker_unlink_and_wal_unlink_is_idempotent() {
        let root_dir = root("b48-crash-idempotent");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000333.csv");
        let c = coordinate(&root, &path).unwrap();
        let bytes = MAGIC.to_vec();
        b48_inject_wal(&root, &c, &bytes);
        // Reproduce the state after C6 step 3: the content-addressed bundle
        // exists, the #44 marker is already unlinked, the empty WAL remains.
        let bundle = b48_archive_dir(&root, &c, &bytes);
        fs::create_dir_all(&bundle).unwrap();
        fs::write(bundle.join("original.wal"), &bytes).unwrap();
        fs::write(bundle.join("original.coordinate"), &c).unwrap();
        fs::write(bundle.join("original.recovery-conflict"), b"{}").unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert!(!wal_path(&root, &c).exists());
        assert_eq!(fs::read(bundle.join("original.wal")).unwrap(), bytes);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert!(!wal_path(&root, &c).exists());
        assert_eq!(fs::read(bundle.join("original.wal")).unwrap(), bytes);
    }

    #[test]
    fn b48_counterexample_legacy_10col_without_settled_after_isolate_refused() {
        let root_dir = root("b48-legacy-10col");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let lock = crate::backfill_util::file_lock(&path);
        let _csv = lock.try_lock().unwrap();
        merge(
            &permit,
            &root,
            &path,
            vec![Row::legacy(candle(DAY, 100.0))],
            "D",
            MergeMode::Upsert,
        )
        .unwrap();
        let wal = wal_path(&root, &c);
        OpenOptions::new()
            .write(true)
            .open(&wal)
            .unwrap()
            .set_len(MAGIC.len() as u64)
            .unwrap();
        let error = recover_coordinate(&permit, &root, &path).unwrap_err();
        assert!(format!("{error:#}").contains("WAL has no valid frame"));
        let wal_before = fs::read(&wal).unwrap();
        let csv_before = fs::read(&path).unwrap();
        let marker_path = b48_marker_reason(&root, &c);
        let marker_before = fs::read(&marker_path).unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(&wal).unwrap(), wal_before);
        assert_eq!(fs::read(&path).unwrap(), csv_before);
        assert_eq!(fs::read(&marker_path).unwrap(), marker_before);
        assert!(!b48_archive_dir(&root, &c, &wal_before).exists());
    }

    #[test]
    fn b48_counterexample_zero_byte_csv_and_hash_mismatch_refused() {
        enum Case {
            EmptyCsv,
            HashMismatch,
            NewDateAfterMax,
            MissingMiddleDate,
            EmptyLine,
            Unregistered,
            TenColumn,
        }
        let cases = [
            Case::EmptyCsv,
            Case::HashMismatch,
            Case::NewDateAfterMax,
            Case::MissingMiddleDate,
            Case::EmptyLine,
            Case::Unregistered,
            Case::TenColumn,
        ];
        for (index, case) in cases.into_iter().enumerate() {
            let root_dir = root(&format!("b48-counter-{index}"));
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let path = Path::new(&root).join("candle-store/krx/D/000444.csv");
            let c = coordinate(&root, &path).unwrap();
            let line = b48_six_col_line(&candle(DAY, 100.0));
            let (date, rows, hash) = b48_aggregate(&root, &c, &line);
            let series = match case {
                Case::EmptyCsv => {
                    b48_write_csv(&root, &c, "");
                    vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])]
                }
                Case::HashMismatch => {
                    b48_write_csv(&root, &c, &line);
                    vec![b48_series(&c, vec![b48_date(&date, rows, &"0".repeat(64), "canonical_rows")])]
                }
                Case::NewDateAfterMax => {
                    let second = b48_six_col_line(&candle(DAY + 86400, 101.0));
                    b48_write_csv(&root, &c, &format!("{line}{second}"));
                    vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])]
                }
                Case::MissingMiddleDate => {
                    let middle = b48_six_col_line(&candle(DAY + 86400, 100.5));
                    let later = b48_six_col_line(&candle(DAY + 2 * 86400, 101.0));
                    b48_write_csv(&root, &c, &format!("{line}{middle}{later}"));
                    let (_, later_rows, later_hash) = b48_aggregate(&root, &c, &later);
                    vec![b48_series(
                        &c,
                        vec![
                            b48_date(&date, rows, &hash, "canonical_rows"),
                            b48_date(
                                &chrono::DateTime::from_timestamp(DAY + 2 * 86400, 0)
                                    .unwrap()
                                    .format("%Y%m%d")
                                    .to_string(),
                                later_rows,
                                &later_hash,
                                "canonical_rows",
                            ),
                        ],
                    )]
                }
                Case::EmptyLine => {
                    b48_write_csv(&root, &c, &format!("{line}\n"));
                    vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])]
                }
                Case::Unregistered => {
                    b48_write_csv(&root, &c, &line);
                    vec![]
                }
                Case::TenColumn => {
                    b48_write_csv(&root, &c, &Row::legacy(candle(DAY, 100.0)).encode());
                    vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])]
                }
            };
            b48_write_ledger(&root, series);
            let wal_bytes = MAGIC.to_vec();
            b48_inject_wal(&root, &c, &wal_bytes);
            let csv_before = fs::read(&path).unwrap();
            crate::candle_wal::recover_startup(&root).unwrap();
            assert_eq!(fs::read(&path).unwrap(), csv_before, "case {index}");
            assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), wal_bytes, "case {index}");
            assert!(!b48_archive_dir(&root, &c, &wal_bytes).exists(), "case {index}");
        }
    }

    #[test]
    fn b48_negative_guards_c1_c2_c3_c4c_refused() {
        // C1: non-MAGIC prefix and a complete frame with a damaged checksum.
        let root_dir = root("b48-negative-c1");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000555.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, b"XXXX");
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), b"XXXX");
        assert!(!b48_archive_dir(&root, &c, b"XXXX").exists());
        fs::remove_file(wal_path(&root, &c).with_extension("coordinate")).unwrap();
        fs::remove_file(wal_path(&root, &c)).unwrap();
        let malformed = {
            let payload = b"{\"kind\":\"PREPARE\",\"tx_id\":\"t\",\"coordinate\":\"candle-store/krx/D/000555.csv\",\"new_sha\":\"x\"}";
            let frame_len = payload.len() as u32;
            let mut bytes = MAGIC.to_vec();
            bytes.extend_from_slice(&frame_len.to_be_bytes());
            bytes.extend_from_slice(&[0u8; 32]);
            bytes.extend_from_slice(payload);
            bytes
        };
        b48_inject_wal(&root, &c, &malformed);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), malformed);
        assert!(!b48_archive_dir(&root, &c, &malformed).exists());

        // C2: Legacy marker with a non-#44 reason is not accepted.
        let root_dir = self::root("b48-negative-c2");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000556.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            b48_marker_reason(&root, &c),
            serde_json::to_vec(&serde_json::json!({
                "coordinate":c,"error_class":"other","reason":"not #44"
            }))
            .unwrap(),
        )
        .unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());

        // C3: a matching settled receipt blocks cleanup.
        let root_dir = self::root("b48-negative-c3");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000557.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        fs::write(
            directory(&root).join("tx-negative.settled.json"),
            serde_json::to_vec(&serde_json::json!({"coordinate":c})).unwrap(),
        )
        .unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());

        // C4-c: LegacyV0 US CSV is conservatively refused.
        let root_dir = self::root("b48-negative-c4c");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/us/D/ABCD.csv");
        let c = coordinate(&root, &path).unwrap();
        let line = b48_six_col_line(&candle(DAY, 100.0));
        b48_write_csv(&root, &c, &line);
        let (date, rows, hash) = b48_aggregate(&root, &c, &line);
        b48_write_ledger(
            &root,
            vec![b48_series(&c, vec![b48_date(&date, rows, &hash, "canonical_rows")])],
        );
        b48_inject_wal(&root, &c, MAGIC);
        crate::candle_wal::recover_startup(&root).unwrap();
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(!b48_archive_dir(&root, &c, MAGIC).exists());
    }

    #[test]
    fn b48_refused_and_errors_never_escalate_to_global_startup_block() {
        // Legacy: settled-scan cap exceeded only isolates this coordinate.
        let root_dir = root("b48-global-legacy");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/000666.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        fs::create_dir_all(directory(&root)).unwrap();
        for name in ["a.settled.json", "b.settled.json"] {
            fs::write(
                directory(&root).join(name),
                serde_json::to_vec(&serde_json::json!({"coordinate":"other"})).unwrap(),
            )
            .unwrap();
        }
        let limit_guard = super::empty_wal_cleanup::test_limits::set_settled_max_files(1);
        crate::candle_wal::recover_startup(&root).unwrap();
        drop(limit_guard);
        let handle = StoreHandle::for_registered_root(Path::new(&root)).unwrap();
        assert!(handle.check_startup_write().is_ok());
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        let healthy = Path::new(&root).join("candle-store/krx/D/000667.csv");
        b48_write_csv(&root, coordinate(&root, &healthy).unwrap().as_str(), "");
        assert!(readable(&healthy));

        // physical-v2: a corrupt settled receipt is a coordinate refusal only.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/000668.csv");
        let c = coordinate(&root, &path).unwrap();
        b48_inject_wal(&root, &c, MAGIC);
        fs::create_dir_all(directory(&root)).unwrap();
        fs::write(directory(&root).join("broken.settled.json"), b"{not json").unwrap();
        crate::candle_wal::recover_startup(&root).unwrap();
        assert!(owner.check_startup_write().is_ok());
        assert_eq!(fs::read(wal_path(&root, &c)).unwrap(), MAGIC);
        assert!(owner.projection_pending(&c));
        let healthy = Path::new(&root).join("candle-store/krx/D/000669.csv");
        let healthy_c = coordinate(&root, &healthy).unwrap();
        assert!(!owner.projection_pending(&healthy_c));
    }

    #[test]
    fn l9_commit_new_after_recovery_preserves_generation_busy_not_recovery_conflict() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        // Remove the WAL so check_commit_readable_new inspects the physical
        // coordinate receipt, clear the verified-receipt cache, and hold parse.
        fs::remove_file(wal_path(&root, &c)).unwrap();
        VERIFIED_COORDINATE_RECEIPTS.lock().unwrap().clear();
        let permit = owner.try_new_write().unwrap();
        let lock = crate::backfill_util::file_lock(&path);
        let _csv = lock.try_lock().unwrap();
        let next = proof_rows(&root, &path, "ls", &[candle(DAY + 86_400, 101.0)]);
        let _parser = owner.parse.lock().unwrap();
        let error = commit_new_after_recovery(&permit, &root, &path, &next, None).unwrap_err();
        let chain = format!("{error:#}");
        assert!(
            !chain.contains("recovery_conflict"),
            "GenerationBusy was misclassified as recovery_conflict: {chain}"
        );
        assert_eq!(
            error.downcast_ref::<StoreError>().unwrap().kind,
            ErrorKind::GenerationBusy
        );
        assert!(is_pre_commit_generation_busy(&error));
    }

    #[tokio::test]
    async fn l9_post_commit_error_never_retried_by_merge_write() {
        let (_fixture, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
        // Anchor legacy US path layout so merge_write targets candle-store/us/D/AAPL.csv.
        let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
        fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        fs::write(&anchor, format!("{DAY},10,11,9,10,1\n")).unwrap();

        AFTER_COMMIT_FAULT.with(|slot| {
            *slot.borrow_mut() = Some((
                PathBuf::from(&root),
                StoreError::new(ErrorKind::GenerationBusy, "injected post-commit busy"),
            ));
        });
        MERGE_RUNTIME_CALLS.with(|count| count.set(0));
        let error = crate::us_candle_store::merge_write(&root, "D", "AAPL", &[candle(DAY, 100.0)])
            .await
            .unwrap_err();
        assert!(
            !is_pre_commit_generation_busy(&error),
            "post-commit error must never be marked pre-commit retryable: {error:#}"
        );
        assert_eq!(
            MERGE_RUNTIME_CALLS.with(|count| count.get()),
            1,
            "post-commit error must fail immediately without retrying merge_runtime"
        );
        // Committed CSV image already exists because fault fired after COMMIT.
        assert!(Path::new(&root).join("candle-store/us/D/AAPL.csv").exists());
        // Synthetic committed=true or non-GenerationBusy errors are never retryable.
        let committed_true = anyhow::Error::new(StoreError::new(
            ErrorKind::GenerationBusy,
            "parser occupied",
        ))
        .context("projection failed for candle-store/us/D/AAPL.csv, tx t1, committed=true");
        assert!(!is_pre_commit_generation_busy(&committed_true));
        let non_busy =
            anyhow::Error::new(StoreError::new(ErrorKind::InvalidFormat, "corrupt"))
                .context(PreCommitGenerationBusy("corrupt".into()));
        assert!(!is_pre_commit_generation_busy(&non_busy));
    }

    fn bt122_committed_store() -> (impl Drop, std::sync::Arc<StoreHandle>, String, PathBuf) {
        let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows).unwrap();
        }
        VERIFIED_COORDINATE_RECEIPTS.lock().unwrap().clear();
        (fixture, owner, root, path)
    }

    #[test]
    fn bt122_check_readable_and_csv_read_absorb_transient_parser_occupied() {
        let (_fixture, owner, _root, path) = bt122_committed_store();
        check_readable(&path).unwrap();
        for single in [true, false] {
            let locked = std::sync::Arc::new(std::sync::Barrier::new(2));
            let holder = {
                let owner = owner.clone();
                let locked = locked.clone();
                std::thread::spawn(move || {
                    let parser = owner.parse.lock().unwrap();
                    locked.wait();
                    std::thread::sleep(Duration::from_millis(10));
                    drop(parser);
                })
            };
            locked.wait();
            if single {
                check_readable(&path).unwrap();
            } else {
                assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 1);
            }
            holder.join().unwrap();
        }
    }

    #[test]
    fn bt122_persistent_parser_occupied_is_not_misclassified_as_recovery_conflict() {
        let (_fixture, owner, _root, path) = bt122_committed_store();
        let _parser = owner.parse.lock().unwrap();
        let started = Instant::now();
        let error = crate::candle_csv::read(&path).unwrap_err();
        let chain = format!("{error:#}");
        assert!(
            !chain.contains("recovery_conflict") && !chain.contains("isolated CSV"),
            "transient busy was misclassified: {chain}"
        );
        assert!(is_generation_busy(&error), "{chain}");
        assert!(is_transient_read_contention(&error));
        // One bounded layer only: 10+20+40 ms of backoff, never multiplied.
        assert!(started.elapsed() < Duration::from_millis(1500));
    }

    #[test]
    fn bt122_r2_warm_cache_single_read_succeeds_while_parser_is_held_and_writers_contend() {
        use crate::historical_reader::{self as history, AssetClass, HistoricalKey};
        struct NoRequests;
        impl history::BackfillSink for NoRequests {
            fn submit(&self, _: history::BackfillRequest) -> Result<(), String> {
                Ok(())
            }
        }
        let key = HistoricalKey { asset: AssetClass::EquityKr, market: "krx".into(), symbol: "005930".into(), timeframe: "D".into(), physical_id: None, identity_map_revision: None };
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        // A second committed coordinate that is NOT read yet = cold (cache miss).
        let cold_path = Path::new(&root).join("candle-store/krx/D/000660.csv");
        crate::candle_wal::bt122_fixture::merge_day(&owner, &root, &cold_path, 0).unwrap();
        let cold_c = coordinate(&root, &cold_path).unwrap();
        // Warm root + page + coordinate caches for the hot coordinate only.
        check_readable(&path).unwrap();
        owner.try_read_view().unwrap().coordinate(&c).unwrap();
        // (a) parser permanently held.
        let mut tamper = None;
        {
            let _parser = owner.parse.lock().unwrap();
            check_readable(&path).unwrap();
            assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 1);
            assert_eq!(history::read_required(&root, key.clone(), None, None, &NoRequests).unwrap().len(), 1);
            owner.try_read_view().unwrap().coordinate(&c).unwrap();
            // Success (not a 70 ms-retry GenerationBusy) proves no parser use.
            // The cold coordinate's coordinate file misses the cache: still GenerationBusy.
            let error = owner.try_read_view().unwrap().coordinate(&cold_c).map(|_| ()).unwrap_err();
            assert!(error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy, "{error:#}");
            // Tampered (cache-missing) root: fail-closed while the parser is held.
            let view = owner.try_read_view().unwrap();
            let file = Path::new(&root)
                .join(crate::series_ledger_store::paths::NAMESPACE)
                .join(view.active().unwrap().metadata_root_ref.clone());
            drop(view);
            let original = fs::read(&file).unwrap();
            let mut bad = original.clone();
            bad[0] ^= 0x01;
            // While the parser is held, the cache-missing tampered root is
            // refused (GenerationBusy); the real tamper check runs below.
            fs::write(&file, &bad).unwrap();
            let held = owner.try_read_view().map(|_| ());
            fs::write(&file, &original).unwrap();
            assert!(held.is_err(), "tampered root read as healthy");
            tamper = Some((file, original, bad));
        }
        let (file, original, bad) = tamper.unwrap();
        fs::write(&file, &bad).unwrap();
        let miss = owner.try_read_view().map(|_| ());
        fs::write(&file, &original).unwrap();
        let error = miss.map(|_| ()).expect_err("tampered root read as healthy");
        assert!(
            error.kind != crate::series_ledger_store::ErrorKind::GenerationBusy,
            "tamper must be rejected as damage, not busy: {error:#}"
        );
        // (b) 14 real writers (7 new coordinates = WF-1 ACTIVE advances, 7
        // updates of existing coordinates) against warm hot-coordinate reads.
        let existing: Vec<PathBuf> = (0..7)
            .map(|i| Path::new(&root).join(format!("candle-store/krx/D/1000{i:02}.csv")))
            .collect();
        for p in &existing {
            crate::candle_wal::bt122_fixture::merge_day(&owner, &root, p, 0).unwrap();
        }
        check_readable(&path).unwrap();
        let start = std::sync::Arc::new(std::sync::Barrier::new(15));
        let done = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let writers: Vec<_> = (0..14)
            .map(|i| {
                let (owner, root, start, done) = (owner.clone(), root.clone(), start.clone(), done.clone());
                let target = if i < 7 {
                    Path::new(&root).join(format!("candle-store/krx/D/2000{i:02}.csv"))
                } else {
                    existing[i - 7].clone()
                };
                std::thread::spawn(move || {
                    start.wait();
                    for n in 1..=3 {
                        // Only transient contention is retried, with a finite cap.
                        let mut attempts = 0;
                        loop {
                            match crate::candle_wal::bt122_fixture::merge_day(&owner, &root, &target, n) {
                                Ok(_) => break,
                                Err(e) if (is_transient_read_contention(&e) || is_generation_busy(&e)) && attempts < 400 => {
                                    attempts += 1;
                                    std::thread::sleep(Duration::from_millis(2));
                                }
                                Err(e) => panic!("writer failed after {attempts} retries: {e:#}"),
                            }
                        }
                    }
                    done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                })
            })
            .collect();
        start.wait();
        let mut reads = 0;
        while done.load(std::sync::atomic::Ordering::SeqCst) < 14 || reads < 50 {
            check_readable(&path).unwrap_or_else(|e| panic!("check_readable failed: {e:#}"));
            assert_eq!(crate::candle_csv::read(&path).unwrap_or_else(|e| panic!("csv read failed: {e:#}")).len(), 1);
            let got = history::read_required(&root, key.clone(), None, None, &NoRequests)
                .unwrap_or_else(|e| panic!("read_required failed: {e}"));
            assert_eq!(got.len(), 1);
            reads += 1;
        }
        for w in writers {
            w.join().unwrap();
        }
        // Every written coordinate holds its rows (day 0 for existing ones plus 1..=3).
        for i in 0..7 {
            let created = Path::new(&root).join(format!("candle-store/krx/D/2000{i:02}.csv"));
            assert_eq!(crate::candle_csv::read(&created).unwrap().len(), 3, "new {i}");
            assert_eq!(crate::candle_csv::read(&existing[i]).unwrap().len(), 4, "existing {i}");
        }
    }

    #[test]
    fn bt122_runtime_precheck_busy_never_latches_pending_on_healthy_coordinate() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        let permit = owner.try_new_write().unwrap();
        {
            let _parser = owner.parse.lock().unwrap();
            let error = ensure_new_wal_ready(&permit, &root, &c).unwrap_err();
            assert!(is_generation_busy(&error), "{error:#}");
        }
        assert!(!owner.projection_pending(&c), "busy pre-check latched pending");
        check_readable(&path).unwrap();
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 1);
    }

    #[test]
    fn bt122_busy_never_overwrites_existing_damage_reason() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        let wal = wal_path(&root, &c);
        for reason in ["evidence_conflict", "recovery_conflict"] {
            owner.set_projection_pending(&c, Some(reason));
            let permit = owner.try_new_write().unwrap();
            {
                let _parser = owner.parse.lock().unwrap();
                for latch in [false, true] {
                    let error = recover_new_coordinate(&root, &c, &permit, &wal, latch).err();
                    assert!(error.as_ref().is_none_or(is_generation_busy));
                }
            }
            drop(permit);
            assert_eq!(
                owner.audit_recovery_snapshot().unwrap().1.get(&c).map(String::as_str),
                Some(reason)
            );
            let error = check_readable(&path).unwrap_err();
            assert!(!is_transient_read_contention(&error), "{error:#}");
            let error = crate::candle_csv::read(&path).unwrap_err();
            assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        }
    }

    #[test]
    fn bt122_active_commit_wait_is_event_based_and_instant_when_inactive() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        // No active commit: immediate true.
        assert!(owner.wait_active_commit_clear(&c, Duration::from_secs(5)));
        // Active commit longer than the whole bounded backoff (70 ms): only
        // the completion event lets the reader succeed.
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        let guard = owner.begin_active_commit(&c);
        let finisher = {
            let owner = owner.clone();
            let c = c.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                owner.set_projection_pending(&c, None);
                drop(guard);
            })
        };
        check_readable(&path).unwrap();
        finisher.join().unwrap();
        assert!(!owner.is_commit_active(&c));
    }

    #[test]
    fn bt122_inactive_recovery_pending_fails_closed_without_waiting() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        assert!(!owner.is_commit_active(&c));
        let started = Instant::now();
        let error = check_readable(&path).unwrap_err();
        assert!(!is_transient_read_contention(&error), "{error:#}");
        assert!(format!("{error:#}").contains("recovery_pending"), "{error:#}");
        assert!(started.elapsed() < Duration::from_millis(1500), "inactive pending waited");
    }

    fn bt122_pending_reason(owner: &StoreHandle, c: &str) -> Option<String> {
        owner.audit_recovery_snapshot().unwrap().1.get(c).cloned()
    }

    #[test]
    fn bt122_latch_branch_only_for_startup_and_never_over_damage() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        let wal = wal_path(&root, &c);
        // (a) runtime pre-check (latch=false): busy surfaces, nothing latched.
        BT122_BUSY_ONCE.with(|slot| slot.set(true));
        {
            let permit = owner.try_new_write().unwrap();
            let error = ensure_new_wal_ready(&permit, &root, &c).unwrap_err();
            assert!(is_generation_busy(&error), "{error:#}");
        }
        assert!(!BT122_BUSY_ONCE.with(|slot| slot.get()), "latch branch not reached");
        assert_eq!(bt122_pending_reason(&owner, &c), None);
        // (b) runtime recovery scan: never latches.
        BT122_BUSY_ONCE.with(|slot| slot.set(true));
        {
            let permit = owner.try_new_write().unwrap();
            let _ = recover_new_wal(&root, &permit, None, RecoveryContext::Runtime);
        }
        assert!(!BT122_BUSY_ONCE.with(|slot| slot.get()), "runtime scan did not reach the branch");
        assert_eq!(bt122_pending_reason(&owner, &c), None);
        // (c) startup (latch=true): latches a healthy coordinate ...
        BT122_BUSY_ONCE.with(|slot| slot.set(true));
        {
            let permit = owner.try_new_write().unwrap();
            let error = recover_new_coordinate(&root, &c, &permit, &wal, true).unwrap_err();
            assert!(is_generation_busy(&error), "{error:#}");
        }
        assert_eq!(bt122_pending_reason(&owner, &c).as_deref(), Some("generation_busy"));
        // ... but never overwrites an existing damage reason.
        for reason in ["evidence_conflict", "recovery_conflict"] {
            owner.set_projection_pending(&c, Some(reason));
            BT122_BUSY_ONCE.with(|slot| slot.set(true));
            {
                let permit = owner.try_new_write().unwrap();
                let error = recover_new_coordinate(&root, &c, &permit, &wal, true).unwrap_err();
                assert!(is_generation_busy(&error), "{error:#}");
            }
            assert_eq!(bt122_pending_reason(&owner, &c).as_deref(), Some(reason));
        }
        owner.set_projection_pending(&c, None);
    }

    #[test]
    fn bt122_warm_decode_caches_still_fail_closed_on_one_byte_tamper() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        check_readable(&path).unwrap(); // warm root + page + coordinate caches
        owner.try_read_view().unwrap().coordinate(&c).unwrap();
        let view = owner.try_read_view().unwrap();
        let ns = Path::new(&root).join(crate::series_ledger_store::paths::NAMESPACE);
        let entry = view.metadata_entry(&c).unwrap().unwrap();
        let referenced = [
            ("root", vec![view.active().unwrap().metadata_root_ref.clone()]),
            (
                "page",
                view.root()
                    .unwrap()
                    .pages
                    .iter()
                    .filter(|p| p.bucket == crate::candle_csv::sha(c.as_bytes())[..2])
                    .map(|p| p.path.clone())
                    .collect(),
            ),
            ("coordinate", vec![entry.payload_ref.clone()]),
        ];
        drop(view);
        for (kind, refs) in referenced {
            assert!(!refs.is_empty(), "no {kind} files");
            for file in refs.iter().map(|r| ns.join(r)) {
                let original = fs::read(&file).unwrap();
                let mut bad = original.clone();
                bad[0] ^= 0x01;
                fs::write(&file, &bad).unwrap();
                let result = (|| -> Result<()> {
                    check_readable(&path)?;
                    owner.try_read_view()?.coordinate(&c)?;
                    Ok(())
                })();
                fs::write(&file, &original).unwrap();
                let error = result.expect_err(&format!("tampered {kind} file read as healthy"));
                assert!(!is_transient_read_contention(&error), "{kind}: {error:#}");
            }
        }
        check_readable(&path).unwrap();
    }

    #[test]
    fn bt122_warm_cache_hits_still_charge_the_budgets() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        check_readable(&path).unwrap();
        let view = owner.try_read_view().unwrap();
        view.coordinate(&c).unwrap(); // warm page + coordinate caches
        {
            let _all = owner.metadata.reserve(owner.metadata.remaining()).unwrap();
            let error = owner.try_read_view().err().unwrap();
            assert_eq!(error.kind, ErrorKind::CapacityExceeded);
        }
        {
            let _all = owner.transient.reserve(owner.transient.remaining()).unwrap();
            let error = view.coordinate(&c).err().unwrap();
            assert_eq!(error.kind, ErrorKind::CapacityExceeded);
        }
        owner.try_read_view().unwrap().coordinate(&c).unwrap();
    }

    #[test]
    fn bt122_torn_read_across_completed_commit_retries_instead_of_recovery_conflict() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let mut committed = false;
        // The WAL (generation N-1) is read first; inside the CSV-hash callback a
        // whole commit on the same coordinate begins and finishes, so the CSV
        // is generation N when it is hashed.
        check_readable_with_csv_sha(&path, |p| {
            if !committed {
                committed = true;
                crate::candle_wal::bt122_fixture::merge_day(&owner, &root, p, 1).unwrap();
            }
            file_sha(p)
        })
        .expect("torn read across a completed commit must retry, not fail");
        assert!(committed);
        // Real corruption: no commit, sequence unchanged -> immediate conflict.
        let c = coordinate(&root, &path).unwrap();
        let seq = owner.coordinate_commit_seq(&c);
        let mut calls = 0;
        let error = check_readable_with_csv_sha(&path, |_| {
            calls += 1;
            Ok(Some("0".repeat(64)))
        })
        .unwrap_err();
        assert_eq!(calls, 1, "real damage must not be retried");
        assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(!is_transient_read_contention(&error));
        assert_eq!(owner.coordinate_commit_seq(&c), seq);
    }

    #[test]
    fn bt122_real_wal_and_csv_corruption_still_fail_closed_immediately() {
        let (_fixture, _owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        let original_csv = fs::read(&path).unwrap();
        fs::write(&path, [original_csv.as_slice(), b"1,2,3,4,5,6\n"].concat()).unwrap();
        let error = check_readable(&path).unwrap_err();
        assert!(!is_transient_read_contention(&error), "{error:#}");
        let error = crate::candle_csv::read(&path).unwrap_err();
        assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(!is_transient_read_contention(&error), "{error:#}");
        fs::write(&path, &original_csv).unwrap();
        check_readable(&path).unwrap();

        let wal = wal_path(&root, &c);
        let original_wal = fs::read(&wal).unwrap();
        fs::write(&wal, b"").unwrap();
        let error = check_readable(&path).unwrap_err();
        assert!(!is_transient_read_contention(&error), "{error:#}");
        let error = crate::candle_csv::read(&path).unwrap_err();
        assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
        assert!(!is_transient_read_contention(&error), "{error:#}");
        fs::write(&wal, original_wal).unwrap();
    }

    fn bt168_provider_proof(raw: &str, tag: &str) -> ProviderProof {
        ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            request_date_start: "20260901".into(),
            request_date_end: "20260905".into(),
            request_hash: sha(format!("bt168:{tag}").as_bytes()),
            raw_response: raw.into(),
            response_hash: sha(raw.as_bytes()),
            response_at: "2026-09-06T00:00:00Z".into(),
            end_proof: Some(EndProof::TrContN),
            ..Default::default()
        }
    }

    #[test]
    fn bt168_existing_coordinate_commit_fsync_budget() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let initial = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &initial).unwrap();
        }
        // Next page: raw provider bytes are pre-saved (typical KIS raw_save),
        // existing .coordinate descriptor and WAL already exist.
        let raw = r#"{"rsp_cd":"00000","fixture":"bt168-budget-2","pad":"0123456789012345678901234567890123456789"}"#;
        let page = bt168_provider_proof(raw, "budget-2");
        crate::candle_ingestion::persist_provider_raw(&root, &page, false).unwrap();
        crate::series_ledger_store::paths::FSYNC_COUNT.with(|count| count.set(0));
        crate::candle_provenance::reset_provenance_fsync_count();
        reset_wal_fsync_count();
        let rows = crate::candle_provenance::attribute_with(
            &root,
            &c,
            &[candle(DAY + 86_400, 101.0)],
            "D",
            vec![page],
        )
        .unwrap();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        let provenance = crate::candle_provenance::provenance_fsync_count();
        let wal = wal_fsync_count();
        let paths = crate::series_ledger_store::paths::FSYNC_COUNT.with(|count| count.get());
        let total = provenance + wal + paths;
        eprintln!(
            "BT168_EXISTING_COORDINATE_FSYNC total={total} provenance={provenance} wal={wal} paths={paths}"
        );
        assert!(
            total <= 14,
            "existing-coordinate commit fsync budget exceeded: total={total} provenance={provenance} wal={wal} paths={paths}"
        );

        // (c) Existing-coordinate ledger payload replace must fsync exactly the
        // file and its immediate parent series/{h2} directory (2 fsyncs total).
        let stored = crate::candle_csv::read(&path).unwrap();
        let body: String = stored.iter().map(Row::encode).collect();
        crate::series_ledger_store::paths::FSYNC_COUNT.with(|count| count.set(0));
        let permit = owner.try_new_write().unwrap();
        crate::series_ledger_store::writer::apply_wal_rows(
            &root,
            &c,
            &stored,
            None,
            "bt168-writer-fsync",
            &sha(body.as_bytes()),
            &permit,
        )
        .unwrap();
        drop(permit);
        let writer_fsyncs = crate::series_ledger_store::paths::FSYNC_COUNT.with(|count| count.get());
        assert_eq!(
            writer_fsyncs, 2,
            "existing coordinate replace must fsync file + leaf parent only"
        );

        // (a) Tampered immutable file must fail closed regardless of a cache
        // hit (same length/inode keeps the cache key unchanged).
        let durable_root = crate::test_temp::TestTempDir::new("bt168-durable");
        let immutable_path = durable_root.join("immutable.json");
        crate::candle_provenance::reset_provenance_fsync_count();
        crate::candle_provenance::immutable_with(&immutable_path, "abc", true).unwrap();
        assert_eq!(crate::candle_provenance::provenance_fsync_count(), 2);
        crate::candle_provenance::immutable_with(&immutable_path, "abc", true).unwrap();
        assert_eq!(
            crate::candle_provenance::provenance_fsync_count(),
            2,
            "same verified inode must skip repeat fsync"
        );
        std::fs::write(&immutable_path, "abd").unwrap();
        let collision = crate::candle_provenance::immutable_with(&immutable_path, "abc", true)
            .unwrap_err();
        assert!(
            collision.to_string().contains("immutable evidence collision"),
            "{collision:#}"
        );

        // (b) Same path deleted and recreated as a new inode must not hit the
        // stale cache entry; sync must run again.
        use std::os::unix::fs::MetadataExt;
        let old_handle = std::fs::File::open(&immutable_path).unwrap();
        let old_inode = old_handle.metadata().unwrap().ino();
        std::fs::remove_file(&immutable_path).unwrap();
        std::fs::write(&immutable_path, "abc").unwrap();
        let new_inode = std::fs::metadata(&immutable_path).unwrap().ino();
        assert_ne!(old_inode, new_inode, "fixture must allocate a new inode");
        crate::candle_provenance::reset_provenance_fsync_count();
        crate::candle_provenance::immutable_with(&immutable_path, "abc", false).unwrap();
        assert_eq!(
            crate::candle_provenance::provenance_fsync_count(),
            2,
            "new inode must be fsynced again"
        );
        drop(old_handle);
    }

    #[test]
    fn bt168_merge_runtime_tags_busy_from_deferred_ready_check() {
        let (_fixture, owner, root, path) = bt122_committed_store();
        let c = coordinate(&root, &path).unwrap();
        let rows = proof_rows(&root, &path, "ls", &[candle(DAY + 86_400, 101.0)]);
        BT122_BUSY_ONCE.with(|slot| slot.set(true));
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            let error = merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap_err();
            assert!(
                is_pre_commit_generation_busy(&error),
                "deferred ready-check busy must be tagged pre-commit: {error:#}"
            );
        }
        assert!(!BT122_BUSY_ONCE.with(|slot| slot.get()));
        assert_eq!(bt122_pending_reason(&owner, &c), None);
    }

    #[test]
    fn bt168_existing_coordinate_merge_verifies_proofs_once() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let raw1 = r#"{"rsp_cd":"00000","fixture":"bt168-p1"}"#;
        let p1 = bt168_provider_proof(raw1, "p1");
        let rows1 = crate::candle_provenance::attribute_with(
            &root,
            &c,
            &[candle(DAY, 100.0)],
            "D",
            vec![p1],
        )
        .unwrap();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows1).unwrap();
        }
        let raw2 = format!(
            "{{\"rsp_cd\":\"00000\",\"fixture\":\"bt168-p2\",\"pad\":\"{}\"}}",
            "x".repeat(73)
        );
        let p2 = bt168_provider_proof(&raw2, "p2");
        let rows2 = crate::candle_provenance::attribute_with(
            &root,
            &c,
            &[candle(DAY + 86_400, 101.0)],
            "D",
            vec![p2],
        )
        .unwrap();
        let proof1 = crate::candle_provenance::path(&root, &rows1[0].proof_id);
        let proof2 = crate::candle_provenance::path(&root, &rows2[0].proof_id);
        let raw1_path = Path::new(&root)
            .join("candle-ingestion/provider-raw")
            .join(format!("{}.json", sha(raw1.as_bytes())));
        let raw2_path = Path::new(&root)
            .join("candle-ingestion/provider-raw")
            .join(format!("{}.json", sha(raw2.as_bytes())));
        let proof_bytes = |path: &Path| fs::metadata(path).unwrap().len();
        let l1 = proof_bytes(&proof1);
        let l2 = proof_bytes(&proof2);
        let r1 = proof_bytes(&raw1_path);
        let r2 = proof_bytes(&raw2_path);

        // The 1-stage cold-cache invariant below is unchanged: clear the
        // process-local proof cache that commit_new populated for proof1.
        crate::candle_provenance::clear_verified_proof_cache_for_root(&root);
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows2.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        let counts = capture.counts();
        drop(capture);
        let proof_read = counts.bytes[crate::boot_recovery_metrics::Source::Proof as usize];
        let raw_read = counts.bytes[crate::boot_recovery_metrics::Source::Raw as usize];
        eprintln!(
            "BT168_PROOF_VERIFY_READS proof={proof_read} expected={} raw={raw_read} expected={}",
            l1 + l2,
            r1 + r2
        );
        // Each small proof is authenticated and parsed from one bounded read
        // and its raw page is read once. P1 was verified only in the existing
        // CSV scan and P2 only in the incremental new-row verification.
        assert_eq!(proof_read, l1 + l2);
        assert_eq!(raw_read, r1 + r2);
        let _ = &proof2;

        // Existing CSV damage must still fail closed for Upsert and Replace:
        // old-row verification stays mandatory before any replacement.
        let original_csv = fs::read(&path).unwrap();
        let mut corrupt_csv = original_csv.clone();
        corrupt_csv.extend_from_slice(b"1,2,3\n");
        fs::write(&path, &corrupt_csv).unwrap();
        for mode in [MergeMode::Upsert, MergeMode::Replace] {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            let error = merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows2.as_slice(),
                "D",
                mode,
            )
            .unwrap_err();
            assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
            assert_eq!(
                bt122_pending_reason(&owner, &c).as_deref(),
                Some("evidence_conflict"),
                "deferred CSV failure must preserve the M2 evidence latch"
            );
            owner.set_projection_pending(&c, None);
        }
        owner.set_projection_pending(&c, None);
        fs::write(&path, &original_csv).unwrap();

        // Corrupted referenced proof on the existing CSV must also fail closed
        // under Replace (the retained merged_rows_inner old verification).
        let original_proof1 = fs::read(&proof1).unwrap();
        fs::write(&proof1, [original_proof1.as_slice(), b" "].concat()).unwrap();
        for mode in [MergeMode::Upsert, MergeMode::Replace] {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            let error = merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows2.as_slice(),
                "D",
                mode,
            )
            .unwrap_err();
            assert!(format!("{error:#}").contains("proof_id mismatch"), "{error:#}");
            assert_eq!(
                bt122_pending_reason(&owner, &c).as_deref(),
                Some("evidence_conflict"),
                "deferred proof failure must preserve the M2 evidence latch"
            );
            owner.set_projection_pending(&c, None);
        }
        owner.set_projection_pending(&c, None);
        fs::write(&proof1, &original_proof1).unwrap();

        // Staged .tmp row mismatch and hash mismatch remain fail-closed.
        let staged_root = crate::test_temp::TestTempDir::new("bt168-staged");
        let staged_path = staged_root.join("staged.tmp");
        let mut changed = rows2.clone();
        changed[0].candle.volume += 1.0;
        changed[0].seal();
        let changed_body: String = changed.iter().map(Row::encode).collect();
        fs::write(&staged_path, &changed_body).unwrap();
        let mut checked = crate::candle_authority::Rows::open(
            staged_root.as_str(),
            &staged_path,
            &sha(changed_body.as_bytes()),
        )
        .unwrap();
        let error = verify_staged_csv_rows(&mut checked, &rows2).unwrap_err();
        assert!(
            error.to_string().contains("staged row differs from input"),
            "{error:#}"
        );
        let original_body: String = rows2.iter().map(Row::encode).collect();
        let crlf_body = original_body.replace('\n', "\r\n");
        fs::write(&staged_path, &crlf_body).unwrap();
        let mut checked = crate::candle_authority::Rows::open(
            staged_root.as_str(),
            &staged_path,
            &sha(original_body.as_bytes()),
        )
        .unwrap();
        let error = verify_staged_csv_rows(&mut checked, &rows2).unwrap_err();
        assert!(
            error.to_string().contains("canonical CSV hash mismatch"),
            "{error:#}"
        );
    }

    fn bt168_stage2_raw_path(root: &str, hash: &str) -> PathBuf {
        Path::new(root)
            .join("candle-ingestion/provider-raw")
            .join(format!("{hash}.json"))
    }

    fn bt168_stage2_pages(
        tag: &str,
        raw_bytes: usize,
        page_count: usize,
    ) -> (Vec<ProviderProof>, Vec<String>) {
        let mut pages = Vec::with_capacity(page_count);
        let mut hashes = Vec::with_capacity(page_count);
        for page_index in 0..page_count {
            let raw = format!(
                "{{\"rsp_cd\":\"00000\",\"tag\":\"{tag}\",\"page\":{page_index},\"pad\":\"{}\"}}",
                "q".repeat(raw_bytes)
            );
            let proof = bt168_provider_proof(&raw, &format!("{tag}-{page_index}"));
            hashes.push(proof.response_hash.clone());
            pages.push(proof);
        }
        (pages, hashes)
    }

    #[test]
    fn bt168_stage2_prestage_runs_outside_active_commit_and_hot_slot() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows1 = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows1).unwrap();
        }
        let rows2 = crate::candle_provenance::attribute_with(
            &root,
            &c,
            &[candle(DAY + 86_400, 101.0)],
            "D",
            vec![bt168_provider_proof(
                r#"{"rsp_cd":"00000","fixture":"bt168-stage2-b3-2"}"#,
                "b3-2",
            )],
        )
        .unwrap();
        let rows3 = crate::candle_provenance::attribute_with(
            &root,
            &c,
            &[candle(DAY + 2 * 86_400, 102.0)],
            "D",
            vec![bt168_provider_proof(
                r#"{"rsp_cd":"00000","fixture":"bt168-stage2-b3-3"}"#,
                "b3-3",
            )],
        )
        .unwrap();

        // Occupy every global hot projection slot. The next writer's staged
        // temp write/verify/fsync must still complete before waiting for a slot.
        let slots: Vec<_> = (0..owner.caps.hot_projection_concurrency)
            .map(|_| {
                let holder = owner.try_new_write().unwrap();
                holder.begin_hot_projection().unwrap()
            })
            .collect();
        let probe = owner.try_new_write().unwrap();
        let owner_for_hook = owner.clone();
        let c_for_hook = c.clone();
        let observed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed_hook = observed.clone();
        STAGE2_PRE_STAGE_HOOK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |tmp: &Path| {
                assert!(
                    !owner_for_hook.is_commit_active(&c_for_hook),
                    "pre-stage must run before begin_active_commit"
                );
                assert!(tmp.exists(), "pre-staged temp must exist before commit");
                assert_eq!(
                    wal_fsync_count(),
                    2,
                    "staged temp file and parent fsync must finish in pre-stage"
                );
                let error = match probe.begin_hot_projection() {
                    Ok(_slot) => panic!("all hot projection slots must remain occupied"),
                    Err(error) => error,
                };
                assert_eq!(error.kind, ErrorKind::GenerationBusy, "{error:?}");
                observed_hook.store(true, std::sync::atomic::Ordering::SeqCst);
                drop(slots);
            }));
        });
        reset_wal_fsync_count();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows2.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        assert!(observed.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 2);

        // A pre-commit failure before before_publish (slot cap reached) must
        // drop the pre-staged temp through StagedTempGuard.
        let slots: Vec<_> = (0..owner.caps.hot_projection_concurrency)
            .map(|_| {
                let holder = owner.try_new_write().unwrap();
                holder.begin_hot_projection().unwrap()
            })
            .collect();
        let error = {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows3.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap_err()
        };
        assert!(is_pre_commit_generation_busy(&error), "{error:#}");
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "pre-staged temp must be removed on pre-commit failure: {leftovers:?}"
        );
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 2);
        drop(slots);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows3.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 3);
    }

    #[test]
    fn bt168_stage2_verified_proof_cache_warm_hit_and_tamper_fail_closed() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let mut old_rows = Vec::new();
        let mut old_proof_stats: Vec<(PathBuf, u64)> = Vec::new();
        let mut old_raw_paths: Vec<Vec<PathBuf>> = Vec::new();
        let mut old_raw_total = 0u64;
        for i in 0..12i64 {
            let (pages, hashes) =
                bt168_stage2_pages(&format!("old{i}"), 48 * 1024, 3);
            let rows = crate::candle_provenance::attribute_with(
                &root,
                &c,
                &[candle(DAY + i * 86_400, 100.0 + i as f64)],
                "D",
                pages,
            )
            .unwrap();
            let proof_path = crate::candle_provenance::path(&root, &rows[0].proof_id);
            let proof_len = fs::metadata(&proof_path).unwrap().len();
            old_proof_stats.push((proof_path, proof_len));
            let raws: Vec<_> = hashes
                .iter()
                .map(|hash| bt168_stage2_raw_path(&root, hash))
                .collect();
            for raw in &raws {
                old_raw_total += fs::metadata(raw).unwrap().len();
            }
            old_raw_paths.push(raws);
            old_rows.extend(rows);
        }
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &old_rows).unwrap();
        }
        let old_proof_total: u64 = old_proof_stats.iter().map(|(_, len)| *len).sum();
        let next_rows = |day_offset: i64, close: f64, tag: &str, raw_bytes: usize| {
            let (pages, hashes) = bt168_stage2_pages(tag, raw_bytes, 1);
            let rows = crate::candle_provenance::attribute_with(
                &root,
                &c,
                &[candle(DAY + day_offset * 86_400, close)],
                "D",
                pages,
            )
            .unwrap();
            let proof_path = crate::candle_provenance::path(&root, &rows[0].proof_id);
            let proof_len = fs::metadata(&proof_path).unwrap().len();
            let raws: Vec<_> = hashes
                .iter()
                .map(|hash| bt168_stage2_raw_path(&root, hash))
                .collect();
            let raw_total: u64 = raws.iter().map(|raw| fs::metadata(raw).unwrap().len()).sum();
            (rows, proof_path, proof_len, raws, raw_total)
        };

        // Cold cache: every historical proof/raw plus the new proof is read.
        crate::candle_provenance::clear_verified_proof_cache_for_root(&root);
        let (cold_rows, _cold_proof, cold_proof_len, _cold_raws, cold_raw_total) =
            next_rows(12, 112.0, "cold", 1024);
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        let started = Instant::now();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                cold_rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        let cold_ms = started.elapsed().as_secs_f64() * 1000.0;
        let cold_counts = capture.counts();
        drop(capture);
        let source = |source: crate::boot_recovery_metrics::Source| source as usize;
        let cold_proof_read =
            cold_counts.bytes[source(crate::boot_recovery_metrics::Source::Proof)];
        let cold_raw_read = cold_counts.bytes[source(crate::boot_recovery_metrics::Source::Raw)];
        assert_eq!(cold_proof_read, old_proof_total + cold_proof_len);
        assert_eq!(cold_raw_read, old_raw_total + cold_raw_total);

        // Warm cache: only the new proof and its raw file are read.
        let (warm_rows, _warm_proof, warm_proof_len, _warm_raws, warm_raw_total) =
            next_rows(13, 113.0, "warm", 1024);
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        let started = Instant::now();
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                warm_rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        let warm_ms = started.elapsed().as_secs_f64() * 1000.0;
        let warm_counts = capture.counts();
        drop(capture);
        let warm_proof_read =
            warm_counts.bytes[source(crate::boot_recovery_metrics::Source::Proof)];
        let warm_raw_read = warm_counts.bytes[source(crate::boot_recovery_metrics::Source::Raw)];
        eprintln!(
            "BT168_STAGE2_PROOF_CACHE old_proofs=12 old_proof_bytes={old_proof_total} old_raw_bytes={old_raw_total} \
             cold_ms={cold_ms:.3} cold_proof_read={cold_proof_read} cold_raw_read={cold_raw_read} \
             warm_ms={warm_ms:.3} warm_proof_read={warm_proof_read} warm_raw_read={warm_raw_read} \
             new_proof_len={warm_proof_len} new_raw_bytes={warm_raw_total}"
        );
        assert_eq!(
            warm_proof_read, warm_proof_len,
            "warm cache must not reread historical proofs"
        );
        assert_eq!(
            warm_raw_read, warm_raw_total,
            "warm cache must not reread historical provider raw"
        );
        assert!(warm_proof_read < cold_proof_read);
        assert!(warm_raw_read < cold_raw_read);

        // (a) Same-length 1-byte proof tamper must fail closed immediately.
        let proof0_path = old_proof_stats[0].0.clone();
        let original_proof0 = fs::read(&proof0_path).unwrap();
        let (tamper_proof_rows, _, _, _, _) = next_rows(14, 114.0, "tamper-proof", 256);
        std::thread::sleep(Duration::from_millis(2));
        let mut tampered_proof = original_proof0.clone();
        let middle = tampered_proof.len() / 2;
        tampered_proof[middle] ^= 1;
        assert_eq!(tampered_proof.len(), original_proof0.len());
        fs::write(&proof0_path, &tampered_proof).unwrap();
        let error = {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                tamper_proof_rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap_err()
        };
        assert!(
            format!("{error:#}").contains("proof_id mismatch"),
            "{error:#}"
        );
        owner.set_projection_pending(&c, None);
        fs::write(&proof0_path, &original_proof0).unwrap();

        // (b) Same-length 1-byte provider raw tamper must fail closed too.
        let raw1_path = old_raw_paths[1][0].clone();
        let original_raw1 = fs::read(&raw1_path).unwrap();
        let (tamper_raw_rows, _, _, _, _) = next_rows(15, 115.0, "tamper-raw", 256);
        std::thread::sleep(Duration::from_millis(2));
        let mut tampered_raw = original_raw1.clone();
        let middle = tampered_raw.len() / 2;
        tampered_raw[middle] ^= 1;
        assert_eq!(tampered_raw.len(), original_raw1.len());
        fs::write(&raw1_path, &tampered_raw).unwrap();
        let error = {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                tamper_raw_rows.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap_err()
        };
        assert!(
            format!("{error:#}").contains("provider raw hash mismatch"),
            "{error:#}"
        );
        owner.set_projection_pending(&c, None);
        fs::write(&raw1_path, &original_raw1).unwrap();

        // (c) Boot/authority verification and release evidence never consult
        // the warm cache; both stream every proof and raw from disk.
        let stored = crate::candle_csv::read(&path).unwrap();
        let all_proof_bytes = old_proof_total + cold_proof_len + warm_proof_len;
        let all_raw_bytes = old_raw_total + cold_raw_total + warm_raw_total;
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        crate::candle_authority::verify(
            &root,
            &c,
            &mut crate::candle_authority::Rows::Slice(&stored),
            None,
        )
        .unwrap();
        let verify_counts = capture.counts();
        drop(capture);
        let verify_proof_read =
            verify_counts.bytes[source(crate::boot_recovery_metrics::Source::Proof)];
        let verify_raw_read =
            verify_counts.bytes[source(crate::boot_recovery_metrics::Source::Raw)];
        assert!(verify_proof_read > 0);
        assert_eq!(verify_proof_read, all_proof_bytes);
        assert_eq!(verify_raw_read, all_raw_bytes);

        let evidence =
            std::cell::RefCell::new(crate::candle_authority::Evidence::new(owner.as_ref()).unwrap());
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        crate::candle_authority::verify_observed(
            &root,
            &c,
            &mut crate::candle_authority::Rows::Slice(&stored),
            None,
            |_, _| Ok(()),
            Some(&evidence),
        )
        .unwrap();
        let observed_counts = capture.counts();
        drop(capture);
        let observed_proof_read =
            observed_counts.bytes[source(crate::boot_recovery_metrics::Source::Proof)];
        let observed_raw_read =
            observed_counts.bytes[source(crate::boot_recovery_metrics::Source::Raw)];
        assert!(observed_proof_read > 0);
        assert_eq!(observed_proof_read, all_proof_bytes);
        assert_eq!(observed_raw_read, all_raw_bytes);
        evidence.borrow().stable().unwrap();
    }

    #[test]
    fn bt168_stage2_krx_finality_dedups_minute_proof_verification_per_call() {
        use chrono::{Datelike, NaiveDate};
        fn day(text: &str) -> NaiveDate {
            NaiveDate::parse_from_str(text, "%Y%m%d").unwrap()
        }
        fn write_calendar(root: &str) {
            let mut entries = Vec::new();
            let mut date = day("20260831");
            while date <= day("20260916") {
                let text = date.format("%Y%m%d").to_string();
                if date.weekday().number_from_monday() >= 6 {
                    entries.push(
                        crate::data_integrity_ledger::weekend_rules::make(
                            "kr",
                            "krx",
                            &text,
                            "20260801",
                            "20261231",
                        )
                        .unwrap(),
                    );
                } else {
                    entries.push(crate::candle_expectations::tests::ordinary(
                        "kr", "krx", date,
                    ));
                }
                date = date.succ_opt().unwrap();
            }
            let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
                schema_version: 2,
                writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
                generated_at: "2026-09-16T00:00:00Z".into(),
                entries,
            };
            crate::data_integrity_ledger::write_market_ledger(
                Path::new(root),
                &ledger,
                crate::calendar_contract::MAX_MARKET_BYTES,
                crate::calendar_contract::MAX_MARKET_ENTRIES,
            )
            .unwrap();
        }
        fn witness_pages() -> Vec<ProviderProof> {
            let mut pages = Vec::new();
            for index in 0..2usize {
                let raw = format!(
                    "{{\"rsp_cd\":\"00000\",\"fixture\":\"bt168-krx-page-{index}\",\"pad\":\"{}\"}}",
                    "m".repeat(4096)
                );
                pages.push(ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: "g3203".into(),
                    request_date_start: "20260901".into(),
                    request_date_end: "20260914".into(),
                    request_hash: sha(format!("bt168-krx-req-{index}").as_bytes()),
                    raw_response: raw.clone(),
                    response_hash: sha(raw.as_bytes()),
                    response_at: "2026-09-15T12:00:00Z".into(),
                    end_proof: Some(EndProof::TrContN),
                    ..Default::default()
                });
            }
            pages
        }
        let dates = [
            "20260901", "20260902", "20260903", "20260904", "20260907",
            "20260908", "20260909", "20260910", "20260911", "20260914",
        ];
        let minute_coordinate = "candle-store/krx/1m/005930.csv";
        let daily_coordinate = "candle-store/krx/D/005930.csv";
        let open_ts = |date: NaiveDate| date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let close_ts = |date: NaiveDate| open_ts(date) + 6 * 3600 + 30 * 60;
        let witness_candle = |ts: i64| Candle::new(ts, 100.0, 101.0, 99.0, 100.0, 10.0);
        let daily_pages = vec![ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            response_at: "2026-09-15T12:00:00Z".into(),
            ..Default::default()
        }];
        let daily_rows: Vec<Row> = dates
            .iter()
            .map(|text| {
                let mut row = Row::legacy(candle(open_ts(day(text)), 100.0));
                row.source = "kis".into();
                row.price_basis = "provider_official".into();
                row.seal();
                row
            })
            .collect();

        // Scenario 1: ten trading days share one minute witness proof.
        let root_dir = crate::test_temp::TestTempDir::new("bt168-stage2-krx-dedup");
        let root = root_dir.to_string_lossy().into_owned();
        write_calendar(&root);
        let mut witnesses = Vec::new();
        for text in &dates {
            let date = day(text);
            witnesses.push(witness_candle(open_ts(date)));
            witnesses.push(witness_candle(close_ts(date)));
        }
        let minute_rows = crate::candle_provenance::attribute_with(
            &root,
            minute_coordinate,
            &witnesses,
            "1m",
            witness_pages(),
        )
        .unwrap();
        let proof_path = crate::candle_provenance::path(&root, &minute_rows[0].proof_id);
        let proof_bytes = fs::metadata(&proof_path).unwrap().len();
        let raw_bytes: u64 = witness_pages()
            .iter()
            .map(|page| {
                fs::metadata(bt168_stage2_raw_path(&root, &page.response_hash))
                    .unwrap()
                    .len()
            })
            .sum();
        let minute_path = Path::new(&root).join(minute_coordinate);
        fs::create_dir_all(minute_path.parent().unwrap()).unwrap();
        let minute_body: String = minute_rows.iter().map(Row::encode).collect();
        fs::write(&minute_path, minute_body).unwrap();
        let capture = crate::boot_recovery_metrics::Capture::start(false);
        let verdicts = crate::candle_wal::krx_finality::classify(
            &root,
            daily_coordinate,
            "D",
            &daily_rows,
            &daily_pages,
        )
        .unwrap()
        .unwrap();
        let counts = capture.counts();
        drop(capture);
        let proof_read = counts.bytes[crate::boot_recovery_metrics::Source::Proof as usize];
        let raw_read = counts.bytes[crate::boot_recovery_metrics::Source::Raw as usize];
        eprintln!(
            "BT168_STAGE2_KRX_FINALITY_DEDUP days={} unique_proofs=1 proof_bytes={proof_bytes} \
             proof_read={proof_read} raw_bytes={raw_bytes} raw_read={raw_read}",
            dates.len()
        );
        assert_eq!(proof_read, 2 * proof_bytes, "proof must be verified once per unique id");
        assert_eq!(raw_read, raw_bytes, "raw must be verified once per unique id");
        assert_eq!(verdicts.len(), dates.len());
        assert!(verdicts.values().all(|v| *v));

        // Scenario 2: one day's witness proof is corrupted; only that day fails.
        let corrupt_dir = crate::test_temp::TestTempDir::new("bt168-stage2-krx-corrupt");
        let corrupt_root = corrupt_dir.to_string_lossy().into_owned();
        write_calendar(&corrupt_root);
        let good_witnesses: Vec<_> = dates[..dates.len() - 1]
            .iter()
            .flat_map(|text| {
                let date = day(text);
                [witness_candle(open_ts(date)), witness_candle(close_ts(date))]
            })
            .collect();
        let bad_date = day(dates[dates.len() - 1]);
        let bad_witnesses = [
            witness_candle(open_ts(bad_date)),
            witness_candle(close_ts(bad_date)),
        ];
        let mut corrupt_rows = crate::candle_provenance::attribute_with(
            &corrupt_root,
            minute_coordinate,
            &good_witnesses,
            "1m",
            witness_pages(),
        )
        .unwrap();
        let bad_rows = crate::candle_provenance::attribute_with(
            &corrupt_root,
            minute_coordinate,
            &bad_witnesses,
            "1m",
            witness_pages(),
        )
        .unwrap();
        let bad_proof = crate::candle_provenance::path(&corrupt_root, &bad_rows[0].proof_id);
        corrupt_rows.extend(bad_rows);
        let corrupt_minute_path = Path::new(&corrupt_root).join(minute_coordinate);
        fs::create_dir_all(corrupt_minute_path.parent().unwrap()).unwrap();
        let corrupt_body: String = corrupt_rows.iter().map(Row::encode).collect();
        fs::write(&corrupt_minute_path, corrupt_body).unwrap();
        let mut bad_bytes = fs::read(&bad_proof).unwrap();
        bad_bytes[0] ^= 1;
        fs::write(&bad_proof, bad_bytes).unwrap();
        let verdicts = crate::candle_wal::krx_finality::classify(
            &corrupt_root,
            daily_coordinate,
            "D",
            &daily_rows,
            &daily_pages,
        )
        .unwrap()
        .unwrap();
        for (index, row) in daily_rows.iter().enumerate() {
            let verdict = verdicts[&row.content_hash()];
            if index == daily_rows.len() - 1 {
                assert!(!verdict, "corrupted day must be held false");
            } else {
                assert!(verdict, "healthy day {index} must stay true");
            }
        }
    }

    #[test]
    fn bt168_stage3_retires_superseded_settled_receipt_after_applied() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = series(&root);
        let c = coordinate(&root, &path).unwrap();
        let rows1 = proof_rows(&root, &path, "kis", &[candle(DAY, 100.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows1).unwrap();
        }
        let (tx1, _) = test_committed_receipt(&root, &c);
        let first_settled = directory(&root).join(format!("{tx1}.settled.json"));
        assert!(first_settled.try_exists().unwrap());

        let rows2 = proof_rows(
            &root,
            &path,
            "kis",
            &[candle(DAY, 100.0), candle(DAY + 86_400, 101.0)],
        );
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            merge_runtime(
                &RuntimeWritePermit::New(permit),
                &root,
                &path,
                rows2.as_slice(),
                "D",
                MergeMode::Upsert,
            )
            .unwrap();
        }
        let (tx2, _) = test_committed_receipt(&root, &c);
        assert_ne!(tx1, tx2);
        assert!(
            !first_settled.try_exists().unwrap(),
            "superseded settled receipt {tx1} must be retired"
        );
        let second_settled = directory(&root).join(format!("{tx2}.settled.json"));
        assert!(second_settled.try_exists().unwrap());

        let report = crate::candle_audit::inspect(
            &owner,
            &c,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        assert_eq!(
            report.outcome,
            crate::candle_audit::Outcome::Verified,
            "{report:?}"
        );
        {
            let permit = owner.try_new_write().unwrap();
            assert!(test_startup_settled(&root, &c, &permit).unwrap());
        }
        let proof_id = rows2.last().unwrap().proof_id.clone();
        let settled = normal_row_settlement(&root, &path, &proof_id)
            .unwrap()
            .expect("settled correction binding");
        assert_eq!(settled.0, tx2);
        assert_eq!(
            settled.1,
            Some(sha(&fs::read(&second_settled).unwrap()))
        );

        let rows3 = proof_rows(&root, &path, "kis", &[candle(DAY + 2 * 86_400, 102.0)]);
        {
            let permit = owner.try_new_write().unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _csv = lock.try_lock().unwrap();
            commit_new(&permit, &root, &path, &rows3).unwrap();
        }
        let (tx3, _) = test_committed_receipt(&root, &c);
        assert!(
            !second_settled.try_exists().unwrap(),
            "commit_new path must retire the previous receipt {tx2}"
        );
        assert!(directory(&root)
            .join(format!("{tx3}.settled.json"))
            .try_exists()
            .unwrap());
    }

}

/// Distinguish IO/admission failures from actual framing/CSV/proof conflicts.
fn is_storage_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        || error
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .is_some()
}

#[cfg(test)]
pub(crate) fn test_write_settled_wal(root: &str, c: &str, tx_id: &str, new_sha: &str) {
    let wal = wal_path(root, c);
    crate::candle_provenance::immutable(&wal.with_extension("coordinate"), c).unwrap();
    append(
        &wal,
        &Record::Prepare {
            tx_id: tx_id.to_owned(),
            coordinate: c.to_owned(),
            old_sha: None,
            new_sha: new_sha.to_owned(),
            proof_ids: vec![],
            temp_name: format!("fixture.{tx_id}.tmp"),
            replace_image: false,
        },
    )
    .unwrap();
    append(
        &wal,
        &Record::Commit {
            tx_id: tx_id.to_owned(),
        },
    )
    .unwrap();
    append(
        &wal,
        &Record::Applied {
            tx_id: tx_id.to_owned(),
        },
    )
    .unwrap();
}

#[cfg(test)]
pub(crate) fn test_committed_receipt(root: &str, coordinate: &str) -> (String, String) {
    let bytes = fs::read(wal_path(root, coordinate)).unwrap();
    let (records, valid) = decode_records(&bytes).unwrap();
    assert_eq!(valid, bytes.len());
    records
        .into_iter()
        .rev()
        .find_map(|record| match record {
            Record::Prepare { tx_id, new_sha, .. } => Some((tx_id, new_sha)),
            _ => None,
        })
        .unwrap()
}

/// Fixture owner for an interrupted PREPARE; consumers never spell WAL paths.
#[cfg(test)]
pub(crate) fn test_prepared_uncommitted(
    permit: &LegacyWritePermit,
    root: &str,
    path: &Path,
    rows: &[Row],
) -> Result<()> {
    let c = coordinate(root, path)?;
    crate::candle_provenance::immutable(&wal_path(root, &c).with_extension("coordinate"), &c)?;
    match commit_steps(permit, root, path, rows, |stage| {
        if stage == 3 {
            bail!("fixture interruption after PREPARE");
        }
        Ok(())
    }) {
        Err(error) if error.to_string() == "fixture interruption after PREPARE" => Ok(()),
        Err(error) => Err(error),
        Ok(_) => bail!("fixture interruption did not fire"),
    }
}

#[cfg(test)]
pub(crate) fn test_committed_unapplied(
    permit: &LegacyWritePermit,
    root: &str,
    path: &Path,
    rows: &[Row],
) -> Result<(String, String)> {
    let c = coordinate(root, path)?;
    crate::candle_provenance::immutable(&wal_path(root, &c).with_extension("coordinate"), &c)?;
    let result = commit_steps(permit, root, path, rows, |stage| {
        if stage == 5 {
            bail!("m2 gate interruption after durable COMMIT")
        }
        Ok(())
    });
    match result {
        Err(error) if error.to_string() == "m2 gate interruption after durable COMMIT" => {
            Ok(test_committed_receipt(root, &c))
        }
        Err(error) => Err(error),
        Ok(_) => bail!("m2 gate interruption did not fire"),
    }
}

/// New-store startup only visits WAL descriptors and their bound coordinates.
/// Proven COMMIT-without-APPLIED coordinates may be redone. Domestic reimport
/// replacement PREPARE-only records may ABORT before rename or COMMIT and redo
/// after rename, after image/provenance validation. Other PREPARE-only records
/// and invalid tails remain untouched. Share runtime's CSV lock, after
/// generation admission and before the projection lock; never wait synchronously
/// on a Tokio writer that may need this runtime thread to finish.
fn recover_new_wal(
    root: &str,
    permit: &NewWritePermit,
    selected: Option<&BTreeSet<PathBuf>>,
    context: RecoveryContext,
) -> Result<()> {
    let result = (|| {
        let entries = match fs::read_dir(directory(root)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let enumeration = crate::boot_recovery_metrics::startup_phase("wal_enumerate");
        let count = fs::read_dir(directory(root))?.try_fold(0u64, |n, entry| {
            let path = entry?.path();
            Ok::<_, std::io::Error>(
                n + u64::from(
                    path.extension().and_then(|x| x.to_str()) == Some("wal")
                        && selected.is_none_or(|s| s.contains(&path)),
                ),
            )
        })?;
        crate::boot_recovery_metrics::total(count);
        if let Some(p) = enumeration {
            p.finish(true);
        }
        let mut items: Vec<(PathBuf, String)> = Vec::new();
        for entry in entries {
            startup_interrupted(root, context)?;
            let path = entry?.path();
            if path.extension().and_then(|x| x.to_str()) != Some("wal")
                || selected.is_some_and(|paths| !paths.contains(&path))
            {
                continue;
            }
            let descriptor = (|| {
                let (bytes, _memory) = permit
                    .view()
                    .read_authority(&path.with_extension("coordinate"), 2)?;
                let c = String::from_utf8(bytes).context("new WAL coordinate UTF-8")?;
                anyhow::ensure!(
                    path == wal_path(root, &c),
                    "observed WAL filename/coordinate mismatch"
                );
                Ok::<_, anyhow::Error>(c)
            })()
            .context("recovery_scope_unresolved: WAL descriptor")?;
            let c = descriptor;
            crate::boot_recovery_metrics::current_coordinate(&c);
            if crate::candle_store::period_reset::check_ready(root, &c).is_err() {
                permit
                    .handle()
                    .set_projection_pending(&c, Some("period_reset_incomplete"));
                crate::boot_recovery_metrics::reason("period_reset_incomplete");
                crate::boot_recovery_metrics::coordinate(false);
                continue;
            }
            items.push((path, c));
        }
        // #48 startup-only batch cleanup. Refusals fall through to ordinary
        // coordinate recovery, which keeps the existing #44 isolation semantics.
        let mut cleaned = BTreeSet::new();
        if context == RecoveryContext::Startup && !items.is_empty() {
            let cleanup_items: Vec<(String, PathBuf)> = items
                .iter()
                .map(|(path, c)| (c.clone(), path.clone()))
                .collect();
            let outcomes = empty_wal_cleanup::startup_cleanup(
                root,
                StoreSelection::New,
                permit.view(),
                permit.handle(),
                &|c| permit.check_coordinate(Path::new(root), c).map(|_| ()).map_err(Into::into),
                &cleanup_items,
            );
            startup_interrupted(root, context)?;
            for (c, outcome) in outcomes {
                match outcome {
                    empty_wal_cleanup::CleanupOutcome::Cleaned => {
                        cleaned.insert(c);
                    }
                    empty_wal_cleanup::CleanupOutcome::Refused { reason } => {
                        tracing::warn!(coordinate=%c, reason=%reason, "empty WAL cleanup refused; keeping #44 fallback");
                    }
                    empty_wal_cleanup::CleanupOutcome::NotCandidate => {}
                }
            }
        }
        startup_interrupted(root, context)?;
        for (path, c) in items {
            startup_interrupted(root, context)?;
            crate::boot_recovery_metrics::current_coordinate(&c);
            if cleaned.contains(&c) {
                crate::boot_recovery_metrics::coordinate(true);
                permit.view().release_cached_metadata_pages()?;
                continue;
            }
            // All access recovery shares the caller's CSV lock. A busy coordinate
            // is pending, never grounds to stop unrelated coordinates.
            validate_recovery_scope(root, &c, permit, &path)?;
            let lock = crate::backfill_util::file_lock(&canonical(root, &c)?);
            let mut skipped = false;
            let mut verified = false;
            match lock.try_lock() {
                Ok(_csv) => {
                    if context == RecoveryContext::Startup
                        && startup::settled(root, &c, permit, &path)?
                    {
                        skipped = true;
                    } else {
                        match recover_new_coordinate(
                            root,
                            &c,
                            permit,
                            &path,
                            context == RecoveryContext::Startup,
                        ) {
                            Ok(status) => verified = status == ProjectionCheck::Satisfied,
                            Err(error)
                                if error.downcast_ref::<StoreError>().is_some_and(|cause| {
                                    cause.kind == ErrorKind::GenerationBusy
                                }) => {}
                            Err(error) => return Err(error),
                        }
                    }
                }
                Err(_) => {
                    crate::boot_recovery_metrics::reason("writer_busy");
                    permit
                        .handle()
                        .set_projection_pending(&c, Some("writer_busy"));
                }
            };
            if skipped {
                crate::boot_recovery_metrics::skipped_settled();
            } else {
                crate::boot_recovery_metrics::coordinate(verified);
            }
            permit.view().release_cached_metadata_pages()?;
        }
        Ok(())
    })();
    if let Err(error) = &result {
        // Runtime scans (e.g. reimport apply) may race a reader's parser.
        // Return that typed contention without revoking global admission.
        // EngineState startup still latches every returned recovery failure.
        if !error
            .downcast_ref::<StoreError>()
            .is_some_and(|cause| cause.kind == ErrorKind::GenerationBusy)
            && !error.is::<crate::candle_store::collection_gate::ShuttingDown>()
        {
            crate::boot_recovery_metrics::scope_failed();
            permit.handle().block_startup_writes(format!("{error:#}"));
        }
    }
    result
}

/// Keep the pinned root when it is still current, so existing-coordinate
/// startup needs only one root/page budget. Publication changes get a fresh
/// snapshot; clearing the old page cache alone cannot refresh its root.
fn current_recovery_view(permit: &NewWritePermit) -> Result<Option<ReadView>> {
    let handle = permit.handle();
    let raw = handle.namespace.read(
        "ACTIVE.json",
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    let (active, _) = crate::series_ledger_store::format::decode_active(&raw.bytes, &handle.caps)?;
    if permit.view().active() == Some(&active) {
        Ok(None)
    } else {
        Ok(Some(open_read_view_with_retry(handle)?))
    }
}

/// Validate the isolation boundary independently of receipt/payload health.
/// Fresh metadata (only this bucket) also catches shared-page damage after a
/// permit was acquired. An absent entry is a known, unpublished coordinate;
/// publishing it is WF-1, not grounds to invent a receipt here.
fn validate_recovery_scope(root: &str, c: &str, permit: &NewWritePermit, wal: &Path) -> Result<()> {
    let result = (|| {
        permit.check_coordinate(Path::new(root), c)?;
        let current = current_recovery_view(permit)?;
        let fresh = current.as_ref().unwrap_or(permit.view());
        fresh.release_cached_metadata_pages()?;
        fresh
            .metadata_entry(c)
            .context("recovery_scope_unresolved: shared metadata page")?;
        let (descriptor, _memory) = fresh
            .read_authority(&wal.with_extension("coordinate"), 2)
            .context("recovery_scope_unresolved: WAL descriptor")?;
        anyhow::ensure!(
            descriptor == c.as_bytes() && wal == wal_path(root, c),
            "recovery_scope_unresolved: WAL descriptor mismatch"
        );
        Ok(())
    })();
    if let Err(error) = &result {
        // Access recovery runs on every write and shares parser/memory budgets
        // with readers. Resource contention rejects this attempt, but proves no
        // descriptor/page/trust defect. Preserve typed causes through context;
        // never infer retryability from a diagnostic string. Startup's outer
        // recovery loop still fails closed if it cannot finish its scan.
        let retryable = error.downcast_ref::<StoreError>().is_some_and(|error| {
            matches!(
                error.kind,
                ErrorKind::GenerationBusy | ErrorKind::CapacityExceeded
            ) || (error.kind == ErrorKind::StorageUnavailable
                && error.io.as_ref().is_some_and(|io| {
                    matches!(
                        io.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::Interrupted
                            | std::io::ErrorKind::TimedOut
                    )
                }))
        });
        if !retryable {
            permit.handle().block_startup_writes(format!("{error:#}"));
        }
    }
    result
}

#[cfg(test)]
thread_local! {
    /// One-shot `GenerationBusy` injected after scope validation, i.e. exactly
    /// inside the latch branch of `recover_new_coordinate`.
    static BT122_BUSY_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn recover_new_coordinate(
    root: &str,
    c: &str,
    permit: &NewWritePermit,
    wal: &Path,
    latch_busy_pending: bool,
) -> Result<ProjectionCheck> {
    recover_new_coordinate_inner(root, c, permit, wal, latch_busy_pending, None, None)
}

fn recover_new_coordinate_inner(
    root: &str,
    c: &str,
    permit: &NewWritePermit,
    wal: &Path,
    latch_busy_pending: bool,
    mut deferred: Option<&mut Option<DeferredWalCheck>>,
    mut previous_applied_tx: Option<&mut Option<String>>,
) -> Result<ProjectionCheck> {
    crate::candle_store::period_reset::check_ready(root, c)?;
    validate_recovery_scope(root, c, permit, wal)?;
    let result = current_recovery_view(permit).and_then(|current| {
        #[cfg(test)]
        if BT122_BUSY_ONCE.with(|slot| slot.replace(false)) {
            return Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied").into());
        }
        let fresh = current.as_ref().unwrap_or(permit.view());
        let slot = deferred.as_mut().map(|slot| &mut **slot);
        new_projection_from_wal_inner(
            root,
            c,
            fresh,
            wal,
            Some(permit),
            slot,
            previous_applied_tx.as_deref_mut(),
        )
    });
    // A redo may have revoked global admission (ACTIVE durability, owner, etc.).
    // Never downgrade that failure to a coordinate-local projection failure.
    validate_recovery_scope(root, c, permit, wal)?;
    if let Err(error) = &result {
        if error.to_string().starts_with("recovery_scope_unresolved:") {
            permit.handle().block_startup_writes(format!("{error:#}"));
            return result;
        }
    }
    let (status, reason) = match result {
        Ok(ProjectionCheck::Satisfied) => (ProjectionCheck::Satisfied, None),
        Ok(ProjectionCheck::EvidenceConflict) => {
            (ProjectionCheck::EvidenceConflict, Some("evidence_conflict"))
        }
        Ok(ProjectionCheck::MissingOrStaleReceipt) => (
            ProjectionCheck::MissingOrStaleReceipt,
            Some("missing_or_stale_receipt"),
        ),
        Ok(ProjectionCheck::StorageUnavailable) => (
            ProjectionCheck::StorageUnavailable,
            Some("storage_unavailable"),
        ),
        Err(error)
            if error
                .downcast_ref::<StoreError>()
                .is_some_and(|cause| cause.kind == ErrorKind::GenerationBusy) =>
        {
            // Runtime pre-checks start no write, so they never latch; boot
            // recovery latches only when no (damage) reason is already set.
            if latch_busy_pending && !permit.handle().projection_pending(c) {
                crate::boot_recovery_metrics::reason("generation_busy");
                permit
                    .handle()
                    .set_projection_pending(c, Some("generation_busy"));
            }
            return Err(error);
        }
        Err(error) => {
            if crate::boot_recovery_metrics::detail_warning() {
                tracing::warn!(coordinate=c, error=%format!("{error:#}"), "M2 coordinate recovery pending");
            }
            (
                ProjectionCheck::StorageUnavailable,
                Some("projection_unavailable"),
            )
        }
    };
    if let Some(reason) = reason {
        crate::boot_recovery_metrics::reason(reason);
        if crate::boot_recovery_metrics::detail_warning() {
            tracing::warn!(coordinate = c, reason, "M2 coordinate recovery pending");
        }
    }
    let deferred_filled = deferred.as_ref().is_some_and(|slot| slot.is_some());
    if !deferred_filled {
        permit.handle().set_projection_pending(c, reason);
    }
    Ok(status)
}

/// Real WAL and same-read canonical bytes are authority; local receipt binding
/// alone never certifies coverage. This runtime observer never uses the startup
/// settlement shortcut and performs no mutation.
pub(crate) fn new_projection(root: &str, c: &str, view: &ReadView) -> Result<ProjectionCheck> {
    crate::candle_store::period_reset::check_ready(root, c)?;
    view.handle().check_startup_write()?;
    if view.handle().projection_pending(c) {
        return Ok(ProjectionCheck::MissingOrStaleReceipt);
    }
    new_projection_from_wal_inner(root, c, view, &wal_path(root, c), None, None, None)
}
fn new_projection_from_wal(
    root: &str,
    c: &str,
    view: &ReadView,
    observed: &Path,
    redo: Option<&NewWritePermit>,
) -> Result<ProjectionCheck> {
    new_projection_from_wal_inner(root, c, view, observed, redo, None, None)
}
fn new_projection_from_wal_inner(
    root: &str,
    c: &str,
    view: &ReadView,
    observed: &Path,
    redo: Option<&NewWritePermit>,
    mut deferred: Option<&mut Option<DeferredWalCheck>>,
    mut previous_applied_tx: Option<&mut Option<String>>,
) -> Result<ProjectionCheck> {
    let _measurement = crate::boot_recovery_metrics::Validation::start();
    crate::boot_recovery_metrics::full_attempted();
    // Enumeration binds this exact WAL pathname to its descriptor before any
    // evidence is accepted. Re-deriving and reading another journal hid corrupt
    // extra WALs whose descriptor aliased a valid coordinate.
    if observed != wal_path(root, c) {
        bail!(
            "observed WAL filename/coordinate mismatch: {}",
            observed.display()
        );
    }
    let state = match cached_wal_transaction(observed, view)? {
        startup::Decoded::Complete(state) => state,
        startup::Decoded::Missing => return Ok(ProjectionCheck::MissingOrStaleReceipt),
        startup::Decoded::Conflict => return Ok(ProjectionCheck::EvidenceConflict),
    };
    let startup::Transaction { prepare, committed, applied, replacement_aborted, last_applied_tx, memory: _prepare_memory, .. } = *state;
    let Some(Record::Prepare {
        tx_id,
        coordinate: stored,
        new_sha,
        proof_ids,
        replace_image,
        old_sha,
        temp_name,
    }) = prepare
    else {
        return Ok(ProjectionCheck::MissingOrStaleReceipt);
    };
    if stored != c {
        // The independently validated descriptor/filename identifies c. The
        // foreign PREPARE is damage to this journal, not to the other series.
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    // A tx ID becomes a settled filename only on the write path. Opaque IDs
    // remain supported, but a WAL cannot make recovery escape its directory.
    if !crate::series_ledger_store::paths::components(&tx_id).is_ok_and(|parts| parts.len() == 1) {
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    if !committed && (!replace_image || redo.is_none()) {
        return Ok(ProjectionCheck::MissingOrStaleReceipt);
    }
    let path = canonical(root, c)?;
    let actual_sha = if replacement_aborted || !committed {
        match crate::candle_authority::hash_file(&path, crate::boot_recovery_metrics::Source::Csv) {
            Ok(hash) => hash,
            Err(error) if crate::candle_authority::is_not_found(&error) => return Ok(ProjectionCheck::EvidenceConflict),
            Err(error) => return Err(error),
        }
    } else { new_sha.clone() };
    if replacement_aborted {
        if old_sha.as_deref() == Some(actual_sha.as_str()) {
            if let Some(slot) = previous_applied_tx.as_deref_mut() {
                *slot = last_applied_tx;
            }
            return Ok(ProjectionCheck::Satisfied);
        }
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    if !committed && old_sha.as_deref() == Some(actual_sha.as_str()) && actual_sha != new_sha {
        // Full replacement only: rename did not happen. Validate the prepared
        // image before ABORT; leave the original projection exactly as it was.
        if temp_name
            != format!(
                "{}.{}.tmp",
                path.file_name().unwrap().to_string_lossy(),
                tx_id
            )
        {
            return Ok(ProjectionCheck::EvidenceConflict);
        }
        let temp = path.with_file_name(&temp_name);
        let mut staged = crate::candle_authority::Rows::open(root, &temp, &new_sha)?;
        crate::candle_authority::verify(root, c, &mut staged, None)?;
        append(observed, &Record::Abort { tx_id })?;
        fs::remove_file(temp)?;
        sync_parent(&path)?;
        if let Some(slot) = previous_applied_tx.as_deref_mut() {
            *slot = last_applied_tx;
        }
        return Ok(ProjectionCheck::Satisfied);
    }
    if actual_sha != new_sha {
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    let defer_verify = committed
        && applied
        && deferred.is_some()
        && !view.handle().projection_pending(c);
    let mut source = if defer_verify {
        None
    } else {
        Some(match crate::candle_authority::Rows::open(root, &path, &new_sha) {
            Ok(source) => source,
            Err(error) if crate::candle_authority::is_not_found(&error) => return Ok(ProjectionCheck::EvidenceConflict),
            Err(error) => return Err(error),
        })
    };
    let row_count = if let Some(source) = source.as_mut() {
        let verification = if applied {
            crate::candle_authority::verify_received(root, c, source, Some(&proof_ids))
        } else {
            crate::candle_authority::verify(root, c, source, Some(&proof_ids))
        };
        match verification {
            Ok(count) => count,
            Err(error) if crate::candle_authority::is_not_found(&error) => return Ok(ProjectionCheck::EvidenceConflict),
            Err(error) if is_storage_error(&error) => return Err(error).context("row provenance authority"),
            Err(_) => return Ok(ProjectionCheck::EvidenceConflict),
        }
    } else {
        0
    };
    if !committed {
        // The verified new canonical image proves rename crossed the commit
        // point. COMMIT/redo use the ordinary v2 publication path below.
        sync_parent(&path)?;
        append(
            observed,
            &Record::Commit {
                tx_id: tx_id.clone(),
            },
        )?;
    }
    if view.metadata_entry(c)?.is_none() {
        let Some(permit) = redo.filter(|_| !applied) else {
            return Ok(ProjectionCheck::MissingOrStaleReceipt);
        };
        let commit = crate::series_ledger_store::writer::redo_new_coordinate(
            root, c, &tx_id, &new_sha, permit,
        )?;
        terminalize_new_projection(root, c, observed, &tx_id, row_count, permit)?;
        crate::boot_recovery_metrics::redo_applied();
        tracing::info!(coordinate=c, %tx_id, epoch=%commit.epoch, "new coordinate intent applied");
        if let Some(slot) = previous_applied_tx.as_deref_mut() {
            *slot = Some(tx_id);
        }
        return Ok(ProjectionCheck::Satisfied);
    }
    let epoch = &view
        .root()
        .context("new projection requires new metadata")?
        .ledger_epoch;
    let Some(permit) = redo.filter(|_| !applied) else {
        // All applied/read-only commits avoid `view.coordinate` (and its
        // parser lock + multi-MB JSON decode) through the verified receipt
        // cache seeded by the successful commit. `verified_coordinate_receipt`
        // still re-hashes the on-disk payload, so tamper misses and falls back
        // to the full coordinate validation.
        let Some(verified) = verified_coordinate_receipt(view, c, false)? else {
            return Ok(ProjectionCheck::MissingOrStaleReceipt);
        };
        let status = match &verified.receipt {
            Some(r)
                if verified.receipt_binding
                    == crate::series_ledger_store::reader::ReceiptBinding::Bound
                    && r.ledger_epoch == *epoch
                    && r.tx_id == tx_id
                    && r.new_sha == new_sha =>
            {
                ProjectionCheck::Satisfied
            }
            _ => ProjectionCheck::MissingOrStaleReceipt,
        };
        let result = if !applied || (status == ProjectionCheck::Satisfied && !same_terminal_transaction(observed, view, &tx_id, &new_sha)?) {
            ProjectionCheck::MissingOrStaleReceipt
        } else {
            status
        };
        if defer_verify && result == ProjectionCheck::Satisfied {
            if let Some(slot) = deferred.as_mut() {
                **slot = Some(DeferredWalCheck {
                    new_sha: new_sha.clone(),
                    proof_ids: proof_ids.clone(),
                });
            }
        }
        if result == ProjectionCheck::Satisfied {
            if let Some(slot) = previous_applied_tx.as_deref_mut() {
                *slot = Some(tx_id.clone());
            }
        }
        return Ok(result);
    };
    let coordinate = view.coordinate(c)?;
    let _status = crate::series_ledger_store::reader::validate_wal_projection(
        &coordinate.envelope,
        epoch,
        &crate::series_ledger_store::WalProjection {
            tx_id: &tx_id,
            new_sha: &new_sha,
            canonical_and_evidence_valid: true,
            storage_available: true,
        },
    )?;
    // A previous tx's intact receipt is expected after a failed projection.
    // A foreign epoch or damaged digest is not evidence of such a failure.
    if coordinate.envelope.projection_receipt.is_some()
        && coordinate.receipt_binding != crate::series_ledger_store::reader::ReceiptBinding::Bound
    {
        return Ok(ProjectionCheck::EvidenceConflict);
    }
    permit.check_coordinate(Path::new(root), c)?;
    // Evidence rows have been released. Summarize the same open inode before
    // reserving only date/payload publication work; no row-count charge.
    let source = source
        .as_mut()
        .context("verified canonical rows missing for redo")?;
    let summary = crate::data_integrity_ledger::summarize_wal_rows(root, c, source)?;
    let _projection_memory = coordinate.reserve_redo(view, &summary)?;
    #[cfg(test)]
    TEST_REDO_RESERVED_BYTES.with(|v| v.set(permit.handle().memory_usage().1));
    tracing::info!(
        coordinate = c,
        reserved_bytes = permit.handle().memory_usage().1,
        "M2 redo transient workspace reserved"
    );
    drop(coordinate);
    let commit = crate::series_ledger_store::writer::redo_wal_summary(
        root,
        c,
        &summary,
        &tx_id,
        &new_sha,
        permit,
        replace_image,
    )?;
    if &commit.epoch != epoch {
        bail!("redo projection epoch changed");
    }
    terminalize_new_projection(root, c, observed, &tx_id, row_count, permit)?;
        crate::boot_recovery_metrics::redo_applied();
    tracing::info!(coordinate=c, %tx_id, epoch=%commit.epoch,
        "M2 committed WAL redo settled and applied");
    if let Some(slot) = previous_applied_tx.as_deref_mut() {
        *slot = Some(tx_id);
    }
    Ok(ProjectionCheck::Satisfied)
}

fn same_terminal_transaction(
    path: &Path,
    view: &ReadView,
    tx: &str,
    expected_sha: &str,
) -> Result<bool> {
    // Recheck ACTIVE, not an entire new metadata root/parser lease.
    let handle = view.handle();
    let raw = handle.namespace.read(
        "ACTIVE.json",
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    let (current, _) = crate::series_ledger_store::format::decode_active(&raw.bytes, &handle.caps)?;
    if Some(&current.ledger_epoch) != view.active().map(|a| &a.ledger_epoch) {
        return Ok(false);
    }
    let startup::Decoded::Complete(state) = cached_wal_transaction(path, view)? else {
        return Ok(false);
    };
    let Some(Record::Prepare { tx_id, new_sha, .. }) = &state.prepare else {
        return Ok(false);
    };
    Ok(state.last_applied
        && state.last_applied_tx.as_deref() == Some(tx)
        && tx_id == tx
        && new_sha == expected_sha)
}

#[cfg(test)]
pub(crate) fn test_startup_settled(root: &str, c: &str, permit: &NewWritePermit) -> Result<bool> {
    startup::settled(root, c, permit, &wal_path(root, c))
}

fn terminalize_new_projection(
    root: &str,
    c: &str,
    observed: &Path,
    tx_id: &str,
    rows_written: usize,
    permit: &NewWritePermit,
) -> Result<()> {
    permit.check_coordinate(Path::new(root), c)?;
    // A fresh view recognizes a just-published candidate. Re-establish ACTIVE
    // durability on restart before terminalizing a previously visible receipt.
    let current = current_recovery_view(permit)?;
    let fresh = current.as_ref().unwrap_or(permit.view());
    let value = fresh.coordinate(c)?;
    let receipt = value
        .envelope
        .projection_receipt
        .as_ref()
        .context("redo receipt absent")?;
    anyhow::ensure!(
        receipt.tx_id == tx_id
            && value.receipt_binding == crate::series_ledger_store::reader::ReceiptBinding::Bound,
        "redo receipt changed"
    );
    if let Err(error) = permit
        .handle()
        .namespace
        .sync_file_chain("ACTIVE.json", permit.handle().uid)
    {
        permit
            .handle()
            .block_startup_writes(format!("ACTIVE publication durability unknown: {error}"));
        return Err(error.into());
    }
    crate::candle_provenance::immutable(
        &directory(root).join(format!("{tx_id}.settled.json")),
        &serde_json::to_string(
            &serde_json::json!({"tx_id":tx_id,"coordinate":c,"rows_written":rows_written}),
        )?,
    )?;
    append(
        observed,
        &Record::Applied {
            tx_id: tx_id.to_owned(),
        },
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "n15_display_storage_tests.rs"]
mod n15_display_storage_tests;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_REDO_RESERVED_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) mod identity_cleanup;
pub(crate) use identity_cleanup::identity_cleanup_replace;

pub(crate) fn prepare_period_reset(root: &str, coordinate: &str, permit: &RuntimeWritePermit) -> Result<()> {
    let path = canonical(root, coordinate)?;
    // #48: `W`/`M`/`Y` are the only period_reset-supported timeframes; the
    // single-coordinate cleanup uses the same finite settled-scan limits.
    let periodic = crate::data_integrity_ledger::series_identity_for_store_ref(coordinate)
        .is_some_and(|identity| matches!(identity.timeframe.as_str(), "W" | "M" | "Y"));
    if periodic {
        let outcome = match permit {
            RuntimeWritePermit::Legacy(p) => {
                // Cleanup is an optional pre-screen. Owner/view failure must not
                // replace the existing recover_coordinate contract below.
                match StoreHandle::for_registered_root(Path::new(root)) {
                    Ok(handle) => match handle.try_read_view() {
                        Ok(view) => empty_wal_cleanup::cleanup_coordinate(
                            root,
                            view.selection(),
                            &view,
                            &handle,
                            &|c| {
                                p.check_coordinate(Path::new(root), c)
                                    .map(|_| ())
                                    .map_err(Into::into)
                            },
                            coordinate,
                        ),
                        Err(error) => empty_wal_cleanup::CleanupOutcome::Refused {
                            reason: format!("cleanup_view: {error}"),
                        },
                    },
                    Err(error) => empty_wal_cleanup::CleanupOutcome::Refused {
                        reason: format!("cleanup_owner: {error}"),
                    },
                }
            }
            RuntimeWritePermit::New(p) => empty_wal_cleanup::cleanup_coordinate(
                root,
                StoreSelection::New,
                p.view(),
                p.handle(),
                &|c| {
                    p.check_coordinate(Path::new(root), c)
                        .map(|_| ())
                        .map_err(Into::into)
                },
                coordinate,
            ),
        };
        match outcome {
            empty_wal_cleanup::CleanupOutcome::Cleaned => {
                tracing::warn!(coordinate, "empty first-PREPARE WAL cleaned before period reset");
            }
            empty_wal_cleanup::CleanupOutcome::Refused { reason } => {
                tracing::warn!(coordinate, reason=%reason, "empty WAL cleanup refused; keeping #44 fallback");
            }
            empty_wal_cleanup::CleanupOutcome::NotCandidate => {}
        }
    }
    match permit {
        RuntimeWritePermit::Legacy(p) => recover_coordinate(p, root, &path),
        RuntimeWritePermit::New(p) => ensure_new_wal_ready(p, root, coordinate),
    }
}

/// Retained validation workload for the performance comparison. The
/// original physical-v2 budget failure is reported separately, never timed as
/// a successful baseline. This test oracle does not publish or relax any cap.
#[cfg(test)]
pub(crate) fn baseline_commit_validation(
    root: &str,
    path: &Path,
    input: &[Row],
    view: &ReadView,
) -> Result<()> {
    use crate::boot_recovery_metrics::{CountRead, Source, Validation};
    use std::io::Read;
    let c = coordinate(root, path)?;
    let read = |p: &Path, source| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        CountRead {
            inner: std::fs::File::open(p)?,
            source,
        }
        .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    {
        let _span = Validation::start();
        let wal = read(&wal_path(root, &c), Source::Wal)?;
        let (_, valid) = decode_records(&wal)?;
        anyhow::ensure!(valid == wal.len(), "baseline WAL tail");
        let bytes = read(path, Source::Csv)?;
        let _hash = sha(&bytes);
        let rows = std::str::from_utf8(&bytes)?
            .lines()
            .map(Row::parse)
            .collect::<Result<Vec<_>>>()?;
        crate::candle_provenance::baseline_verify_impl(root, &c, &rows, None)?;
        let _receipt = view.coordinate(&c)?;
    }
    {
        let _span = Validation::start();
        crate::candle_provenance::baseline_verify_impl(root, &c, input, None)?;
    }
    let body = input.iter().map(Row::encode).collect::<String>();
    {
        let _span = Validation::start();
        let _hash = sha(body.as_bytes());
    }
    {
        let _span = Validation::start();
        let existing = view.coordinate(&c)?.envelope.logical;
        crate::data_integrity_ledger::project_wal_image(
            root,
            &c,
            Some(existing),
            input,
            None,
            false,
        )?;
    }
    {
        let _span = Validation::start();
        let bytes = read(path, Source::Csv)?;
        let rows = std::str::from_utf8(&bytes)?
            .lines()
            .map(Row::parse)
            .collect::<Result<Vec<_>>>()?;
        crate::candle_provenance::baseline_verify_impl(root, &c, &rows, None)?;
        crate::candle_integrity::validate_or_quarantine(
            root,
            &c,
            "csv_v2",
            &rows.iter().map(|r| r.candle).collect::<Vec<_>>(),
        )?;
    }
    for _ in 0..2 {
        let _span = Validation::start();
        let bytes = read(path, Source::Csv)?;
        let _hash = sha(&bytes);
    }
    Ok(())
}

// Read-only audit adapter: shares the actual WAL state machine and retained
// frame reservations. No recovery/terminalization/marker writes are reachable.
#[derive(Debug, thiserror::Error)]
#[error("audit WAL coordinate mismatch")]
pub(crate) struct AuditWalCoordinateMismatch;

pub(crate) struct AuditTransaction {
    pub tx: String,
    pub new_sha: String,
    pub proof_ids: Vec<String>,
    _memory: Option<(crate::series_ledger_store::owner::Ticket, crate::series_ledger_store::owner::Ticket)>,
}
pub(crate) fn audit_transaction(file: fs::File, budget: std::sync::Arc<crate::series_ledger_store::owner::Budget>, c: &str) -> Result<Option<AuditTransaction>> {
    let state = match startup::decode_transaction(frames::Frames::from_file(file, budget)?)? {
        startup::Decoded::Missing => return Ok(None),
        startup::Decoded::Conflict => bail!("audit WAL evidence conflict"),
        startup::Decoded::Complete(state) => state,
    };
    if !state.last_applied || !state.applied || !state.committed { return Ok(None); }
    let Some(Record::Prepare { tx_id, coordinate, new_sha, proof_ids, .. }) = state.prepare else { return Ok(None); };
    if coordinate != c { return Err(AuditWalCoordinateMismatch.into()); }
    anyhow::ensure!(crate::series_ledger_store::paths::components(&tx_id).is_ok_and(|p| p.len() == 1) && crate::candle_csv::is_hash(&new_sha), "audit transaction identity");
    Ok(Some(AuditTransaction { tx: tx_id, new_sha, proof_ids, _memory: state.memory }))
}
pub(crate) fn audit_settlement(bytes: &[u8], c: &str, tx: &str) -> Result<()> {
    startup::audit_settlement(bytes, c, tx)
}

/// BT #122 test fixture shared with `historical_reader` tests: one physical-v2
/// coordinate per call, committed through the runtime merge writer.
#[cfg(test)]
pub(crate) mod bt122_fixture {
    use super::*;
    use crate::candle::Candle;
    use crate::candle_ingestion::{EndProof, ProviderProof};

    pub(crate) const DAY: i64 = 1788220800;

    /// Merge one daily bar (`DAY + n * 86400`) into `path` under the CSV lock.
    pub(crate) fn merge_day(
        owner: &std::sync::Arc<StoreHandle>,
        root: &str,
        path: &Path,
        n: i64,
    ) -> Result<usize> {
        let ts = DAY + n * 86_400;
        let close = 100.0 + n as f64;
        let bar = Candle::new(ts, close, close + 1.0, close - 1.0, close, 100.0);
        let raw = r#"{"rsp_cd":"00000","fixture":"local only"}"#;
        let rows = crate::candle_provenance::attribute_with(
            root,
            &coordinate(root, path)?,
            &[bar],
            "D",
            vec![ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "t8451".into(),
                request_date_start: "20260901".into(),
                request_date_end: "20260905".into(),
                request_hash: sha(b"fixture GET query"),
                raw_response: raw.into(),
                response_hash: sha(raw.as_bytes()),
                response_at: "2026-09-06T00:00:00Z".into(),
                end_proof: Some(EndProof::TrContN),
                ..Default::default()
            }],
        )?;
        let permit = RuntimeWritePermit::New(owner.try_new_write()?);
        let lock = crate::backfill_util::file_lock(path);
        let _csv = lock.blocking_lock();
        merge_runtime(&permit, root, path, rows.as_slice(), "D", MergeMode::Upsert)
    }
}

#[cfg(test)]
mod bt122_historical_reader_tests {
    use super::bt122_fixture::merge_day;
    use crate::historical_reader::{
        read_required, read_required_verified, AssetClass, BackfillRequest, BackfillSink,
        HistoricalKey, HistoricalReadError,
    };
    use std::path::Path;
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

    struct NoSink;
    impl BackfillSink for NoSink {
        fn submit(&self, _request: BackfillRequest) -> Result<(), String> {
            Ok(())
        }
    }

    fn key(symbol: &str) -> HistoricalKey {
        HistoricalKey {
            asset: AssetClass::EquityKr,
            market: "krx".into(),
            symbol: symbol.into(),
            timeframe: "D".into(),
            physical_id: None,
            identity_map_revision: None,
        }
    }

    fn merge_retrying(
        owner: &Arc<crate::series_ledger_store::StoreHandle>,
        root: &str,
        path: &Path,
        n: i64,
    ) {
        for _ in 0..200 {
            match merge_day(owner, root, path, n) {
                Ok(_) => return,
                Err(error) if super::is_transient_read_contention(&error) => {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(error) => panic!("writer failed: {error:#}"),
            }
        }
        panic!("writer starved");
    }

    #[test]
    fn bt122_concurrent_writers_and_backtest_reads_never_fail_with_recovery_conflict() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let symbols = ["BT1220", "BT1221", "BT1222", "BT1229"];
        let paths: Vec<_> = symbols.iter().map(|s| key(s).store_path(&root).unwrap()).collect();
        for path in &paths {
            merge_retrying(&owner, &root, path, 0);
        }
        let done = Arc::new(AtomicBool::new(false));
        let mut writers = Vec::new();
        // Writers: distinct coordinates plus two contending on the same one.
        for (index, path) in [&paths[0], &paths[1], &paths[2], &paths[2]].into_iter().enumerate() {
            let (owner, root, path) = (owner.clone(), root.clone(), path.clone());
            writers.push(std::thread::spawn(move || {
                for n in 1..=12 {
                    merge_retrying(&owner, &root, &path, n + (index as i64 % 2) * 100);
                    // Real ingestion never commits one coordinate back-to-back with
                    // zero gap; a gap lets a reader find a quiet instant.
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
            }));
        }
        let mut readers = Vec::new();
        for (index, symbol) in symbols.iter().cycle().take(4).enumerate() {
            let (root, symbol, done) = (root.clone(), symbol.to_string(), done.clone());
            readers.push(std::thread::spawn(move || {
                let (mut reads, mut transient_busy, mut invalid_store) = (0usize, 0usize, 0usize);
                while reads < 40 || !done.load(Ordering::Acquire) {
                    let result = if index % 2 == 0 {
                        read_required(&root, key(&symbol), None, None, &NoSink)
                    } else {
                        read_required_verified(&root, key(&symbol), &NoSink)
                    };
                    match result {
                        Ok(_) => {}
                        Err(HistoricalReadError::TransientBusy { .. }) => {
                            transient_busy += 1;
                        }
                        Err(error) => {
                            invalid_store += 1;
                            eprintln!("read failed: {error}");
                        }
                    }
                    reads += 1;
                }
                (reads, transient_busy, invalid_store)
            }));
        }
        for writer in writers {
            writer.join().unwrap();
        }
        done.store(true, Ordering::Release);
        for reader in readers {
            let (reads, transient_busy, invalid_store) = reader.join().unwrap();
            eprintln!("bt122 reads={reads} transient_busy={transient_busy} invalid_store={invalid_store}");
            assert!(reads >= 40);
            assert_eq!(invalid_store, 0);
            assert_eq!(transient_busy, 0);
        }
        for symbol in symbols {
            assert!(!read_required(&root, key(symbol), None, None, &NoSink).unwrap().is_empty());
        }
    }

    #[test]
    fn bt122_historical_reader_separates_persistent_transient_busy_from_invalid_store() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = key("BT1223").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &path, 0);
        let cold_path = key("BT1223C").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &cold_path, 0);
        // Warm only BT1223 (root + page + coordinate caches); BT1223C stays cold.
        read_required(&root, key("BT1223"), None, None, &NoSink).unwrap();
        {
            let _parser = owner.parse.lock().unwrap();
            // Warm cache hit: succeeds while the parser is held (BT #122 r2).
            assert!(!read_required(&root, key("BT1223"), None, None, &NoSink).unwrap().is_empty());
            // Cache miss: persistent parser occupation is TransientBusy.
            let result = crate::historical_reader::with_retry_limits(
                std::time::Duration::from_millis(300),
                std::time::Duration::from_millis(150),
                || read_required(&root, key("BT1223C"), None, None, &NoSink),
            );
            match result {
                Err(error @ HistoricalReadError::TransientBusy { .. }) => {
                    assert!(!error.to_string().contains("recovery_conflict"), "{error}");
                    assert!(!error.to_string().contains("invalid candle-store row"), "{error}");
                }
                other => panic!("expected TransientBusy, got {other:?}"),
            }
        }
        let c = super::coordinate(&root, &path).unwrap();
        let wal = super::wal_path(&root, &c);
        let original = std::fs::read(&wal).unwrap();
        std::fs::write(&wal, b"").unwrap();
        match read_required(&root, key("BT1223"), None, None, &NoSink) {
            Err(HistoricalReadError::InvalidStore { reason, .. }) => {
                assert!(reason.contains("recovery_conflict"), "{reason}");
            }
            other => panic!("expected InvalidStore, got {other:?}"),
        }
        std::fs::write(&wal, original).unwrap();
    }

    #[test]
    fn bt122_historical_reader_retry_limit_surfaces_transient_busy() {
        use std::time::{Duration, Instant};
        assert_eq!(
            crate::historical_reader::TRANSIENT_READ_RETRY_LIMIT_INTERNAL,
            Duration::from_secs(30)
        );
        assert_eq!(
            crate::historical_reader::TRANSIENT_READ_RETRY_LIMIT_HTTP,
            Duration::from_secs(20)
        );
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let warm = key("BT1226").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &warm, 0);
        let cold = key("BT1226C").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &cold, 0);
        read_required(&root, key("BT1226"), None, None, &NoSink).unwrap();
        let _parser = owner.parse.lock().unwrap();
        let (internal_limit, http_limit) = (Duration::from_millis(500), Duration::from_millis(120));
        crate::historical_reader::with_retry_limits(internal_limit, http_limit, || {
            let started = Instant::now();
            match read_required(&root, key("BT1226C"), None, None, &NoSink) {
                Err(error @ HistoricalReadError::TransientBusy { .. }) => {
                    assert!(!error.to_string().contains("recovery_conflict"), "{error}");
                }
                other => panic!("expected TransientBusy after internal limit, got {other:?}"),
            }
            let internal_elapsed = started.elapsed();
            assert!(
                internal_elapsed >= Duration::from_millis(420),
                "internal path did not use its injected 500ms limit: {internal_elapsed:?}"
            );
            let started = Instant::now();
            match crate::historical_reader::read_required_http(
                &root,
                key("BT1226C"),
                None,
                None,
                &NoSink,
            ) {
                Err(error @ HistoricalReadError::TransientBusy { .. }) => {
                    assert!(!error.to_string().contains("recovery_conflict"), "{error}");
                }
                other => panic!("expected TransientBusy after HTTP limit, got {other:?}"),
            }
            let http_elapsed = started.elapsed();
            assert!(
                Duration::from_millis(80) <= http_elapsed && http_elapsed < Duration::from_millis(380),
                "HTTP path did not use its injected 120ms limit: {http_elapsed:?}"
            );
        });
    }

    #[test]
    fn bt122_historical_reader_quick_check_does_not_block_on_inner_wait() {
        use std::time::{Duration, Instant};
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = key("BT1228").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &path, 0);
        let c = super::coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        let guard = owner.begin_active_commit(&c);
        let started = Instant::now();
        let result = crate::historical_reader::with_retry_limits(
            Duration::from_millis(220),
            Duration::from_millis(120),
            || read_required(&root, key("BT1228"), None, None, &NoSink),
        );
        let elapsed = started.elapsed();
        drop(guard);
        owner.set_projection_pending(&c, None);
        assert!(matches!(result, Err(HistoricalReadError::TransientBusy { .. })), "{result:?}");
        assert!(
            elapsed >= Duration::from_millis(180) && elapsed < Duration::from_millis(900),
            "quick check must honor the outer limit instead of waiting the 2s inner wait: {elapsed:?}"
        );
    }

    #[test]
    fn bt122_historical_reader_shutdown_ends_retry_wait_promptly() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let warm = key("BT1227").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &warm, 0);
        let cold = key("BT1227C").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &cold, 0);
        read_required(&root, key("BT1227"), None, None, &NoSink).unwrap();
        let _parser = owner.parse.lock().unwrap();
        let outcome: std::sync::Arc<(
            std::sync::Mutex<Option<Result<(), HistoricalReadError>>>,
            std::sync::Condvar,
        )> = std::sync::Arc::new((std::sync::Mutex::new(None), std::sync::Condvar::new()));
        let reader_root = root.clone();
        let reader_outcome = outcome.clone();
        let reader = std::thread::spawn(move || {
            let result =
                read_required(&reader_root, key("BT1227C"), None, None, &NoSink).map(|_| ());
            let (slot, ready) = &*reader_outcome;
            *slot.lock().unwrap() = Some(result);
            ready.notify_one();
        });
        std::thread::sleep(std::time::Duration::from_millis(150));
        let started = std::time::Instant::now();
        crate::candle_store::collection_gate::begin_shutdown(&root);
        let (slot, ready) = &*outcome;
        let mut guard = slot.lock().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let result = loop {
            if let Some(result) = guard.take() {
                break result;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "shutdown must interrupt the transient retry wait"
            );
            let (next, _) = ready.wait_timeout(guard, remaining).unwrap();
            guard = next;
        };
        drop(guard);
        reader.join().unwrap();
        assert!(matches!(result, Err(HistoricalReadError::TransientBusy { .. })), "{result:?}");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "shutdown wait took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn bt122_existing_damage_pending_is_invalid_store_not_transient() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = key("BT1224").store_path(&root).unwrap();
        merge_retrying(&owner, &root, &path, 0);
        let c = super::coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("evidence_conflict"));
        match read_required(&root, key("BT1224"), None, None, &NoSink) {
            Err(HistoricalReadError::InvalidStore { reason, .. }) => {
                assert!(reason.contains("recovery_conflict"), "{reason}");
            }
            other => panic!("expected InvalidStore, got {other:?}"),
        }
    }

}

#[cfg(test)]
mod bt162_stage2_cache_tests {
    use super::*;
    use crate::series_ledger_store::reader::ReceiptBinding;

    fn receipt_key(n: u8) -> VerifiedReceiptKey {
        VerifiedReceiptKey {
            canonical_root: "/synthetic/root".into(),
            coordinate: format!("candle-store/us/D/KEY{n:02}.csv"),
            ledger_epoch: "a".repeat(64),
            payload_ref: format!("series/00/KEY{n:02}.json"),
            eligibility_digest: "b".repeat(64),
            raw_payload_sha256: format!("{n:02}").repeat(32),
        }
    }
    fn receipt_value() -> VerifiedReceipt {
        VerifiedReceipt {
            receipt: None,
            receipt_binding: ReceiptBinding::MissingOrStale,
        }
    }

    #[test]
    fn bt162_stage2_verified_receipt_cache_lru_evicts_single_oldest_not_all() {
        assert_eq!(VERIFIED_RECEIPT_CACHE_CAPACITY, 32_768);
        let mut cache = VerifiedReceiptCache::new();
        for n in 0..4u8 {
            cache.insert(receipt_key(n), receipt_value(), 4);
        }
        assert_eq!(cache.len(), 4);
        assert!(cache.get(&receipt_key(1)).is_some());
        cache.insert(receipt_key(4), receipt_value(), 4);
        assert_eq!(cache.len(), 4);
        assert!(cache.entries.contains_key(&receipt_key(4)));
        assert!(
            !cache.entries.contains_key(&receipt_key(0)),
            "only the oldest single entry may be retired"
        );
        for n in [1u8, 2, 3] {
            assert!(
                cache.entries.contains_key(&receipt_key(n)),
                "recently accessed/retained key {n} must stay"
            );
        }
        // Replacing an existing key refreshes it without evicting a neighbor.
        cache.insert(receipt_key(2), receipt_value(), 4);
        assert_eq!(cache.len(), 4);
        for n in [1u8, 2, 3, 4] {
            assert!(cache.entries.contains_key(&receipt_key(n)));
        }
        cache.clear();
        assert_eq!(cache.len(), 0);
    }
}

#[cfg(test)]
mod bt147_wal_cache_tests {
    use super::*;

    fn candle(ts: i64, close: f64) -> crate::candle::Candle {
        crate::candle::Candle::new(ts, close, close + 1.0, close - 1.0, close, 100.0)
    }

    fn committed_fixture() -> (impl Drop, std::sync::Arc<StoreHandle>, String, PathBuf, String) {
        let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/005940.csv");
        bt122_fixture::merge_day(&owner, &root, &path, 0).unwrap();
        let c = coordinate(&root, &path).unwrap();
        (fixture, owner, root, path, c)
    }

    fn prepare_fields(state: &startup::Decoded) -> (String, String) {
        let startup::Decoded::Complete(state) = state else {
            panic!("expected complete WAL transaction");
        };
        match &state.prepare {
            Some(Record::Prepare { tx_id, new_sha, .. }) => (tx_id.clone(), new_sha.clone()),
            _ => panic!("expected PREPARE"),
        }
    }

    #[test]
    fn bt147_wal_prefix_cache_hits_tail_and_fails_closed_on_middle_tamper() {
        let (_fixture, owner, root, _path, c) = committed_fixture();
        let wal = wal_path(&root, &c);
        clear_verified_wal_cache();
        reset_verified_wal_cache_counts();
        let view = owner.try_read_view().unwrap();

        let first = cached_wal_transaction(&wal, &view).unwrap();
        let (first_tx, first_sha) = prepare_fields(&first);
        {
            let startup::Decoded::Complete(state) = &first else { unreachable!() };
            assert!(state.committed && state.applied && state.last_applied);
        }
        assert_eq!(verified_wal_cache_counts(), (0, 1));

        assert!(same_terminal_transaction(&wal, &view, &first_tx, &first_sha).unwrap());
        assert_eq!(verified_wal_cache_counts(), (1, 1));

        let second = cached_wal_transaction(&wal, &view).unwrap();
        let (second_tx, second_sha) = prepare_fields(&second);
        assert_eq!((second_tx, second_sha), (first_tx, first_sha));
        assert_eq!(verified_wal_cache_counts(), (2, 1));

        // Append a complete second transaction and verify the cached prefix
        // extends with only the new tail frames.
        let tail_tx = "bt147-tail-tx".to_string();
        append(
            &wal,
            &Record::Prepare {
                tx_id: tail_tx.clone(),
                coordinate: c.clone(),
                old_sha: None,
                new_sha: "a".repeat(64),
                proof_ids: vec![],
                temp_name: "tail.tmp".into(),
                replace_image: false,
            },
        )
        .unwrap();
        append(&wal, &Record::Commit { tx_id: tail_tx.clone() }).unwrap();
        append(&wal, &Record::Applied { tx_id: tail_tx.clone() }).unwrap();
        let third = cached_wal_transaction(&wal, &view).unwrap();
        let startup::Decoded::Complete(third_state) = third else {
            panic!("expected complete extended WAL");
        };
        assert_eq!(third_state.last_applied_tx.as_deref(), Some(tail_tx.as_str()));
        assert!(third_state.applied && third_state.last_applied);
        assert_eq!(verified_wal_cache_counts(), (3, 1));

        // One-byte tamper in the middle of the WAL: the cached prefix hash
        // mismatches, the entry is evicted, and the full decoder fails closed.
        let mut bytes = fs::read(&wal).unwrap();
        bytes[HEADER + 4] ^= 0x01;
        fs::write(&wal, &bytes).unwrap();
        let tampered = cached_wal_transaction(&wal, &view).unwrap();
        assert!(matches!(tampered, startup::Decoded::Conflict));
        assert_eq!(verified_wal_cache_counts(), (3, 2));
        let again = cached_wal_transaction(&wal, &view).unwrap();
        assert!(matches!(again, startup::Decoded::Conflict));
        assert_eq!(verified_wal_cache_counts(), (3, 3));
    }

    #[test]
    fn bt147_applied_projection_uses_seeded_receipt_and_fails_closed_on_payload_tamper() {
        let (_fixture, owner, root, _path, c) = committed_fixture();
        clear_verified_wal_cache();
        VERIFIED_RECEIPT_HITS.with(|count| count.set(0));
        VERIFIED_RECEIPT_MISSES.with(|count| count.set(0));
        crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|count| count.set(0));
        let view = owner.try_read_view().unwrap();
        let wal = wal_path(&root, &c);

        let first =
            new_projection_from_wal_inner(&root, &c, &view, &wal, None, None, None).unwrap();
        assert_eq!(first, ProjectionCheck::Satisfied);
        assert_eq!(
            crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.get()),
            0,
            "seeded receipt must avoid view.coordinate on applied commits"
        );
        assert_eq!(
            VERIFIED_RECEIPT_MISSES.with(|c| c.get()),
            0,
            "commit seeding must provide a verified receipt hit"
        );
        assert!(VERIFIED_RECEIPT_HITS.with(|c| c.get()) >= 1);

        // With the parser mutex held, the applied hot path still succeeds:
        // receipt cache + pinned metadata page + WAL prefix cache need no parse.
        let parser = owner.parse.lock().unwrap();
        let again =
            new_projection_from_wal_inner(&root, &c, &view, &wal, None, None, None).unwrap();
        drop(parser);
        assert_eq!(again, ProjectionCheck::Satisfied);
        assert_eq!(
            crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.get()),
            0
        );

        // One-byte payload tamper changes the on-disk hash, misses the cache,
        // and fails closed in the full coordinate read/decode.
        let entry = view.metadata_entry(&c).unwrap().unwrap();
        let payload = Path::new(&root)
            .join(crate::series_ledger_store::paths::NAMESPACE)
            .join(&entry.payload_ref);
        let mut bytes = fs::read(&payload).unwrap();
        bytes[0] ^= 0x01;
        fs::write(&payload, &bytes).unwrap();
        let tampered =
            new_projection_from_wal_inner(&root, &c, &view, &wal, None, None, None);
        assert!(
            !matches!(tampered, Ok(ProjectionCheck::Satisfied)),
            "tampered coordinate payload must fail closed: {tampered:?}"
        );
        assert_eq!(VERIFIED_RECEIPT_MISSES.with(|c| c.get()), 1);
        assert!(
            crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.get()) >= 1
        );
    }

    #[test]
    fn bt147_merged_rows_inner_shares_proof_and_finality_decisions() {
        const F2_DAY: i64 = 1792713600; // 2026-10-23 post-aftermarket fixture.
        let root_dir = crate::test_temp::TestTempDir::new("bt147-finality-cache");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = Path::new(&root).join("candle-store/krx/D/005930.csv");
        let permit = crate::series_ledger_store::legacy_write(&root).unwrap();
        let c = coordinate(&root, &path).unwrap();
        let bars = [
            candle(F2_DAY, 100.),
            candle(F2_DAY + 86_400, 101.),
            candle(F2_DAY + 2 * 86_400, 102.),
        ];
        let rows = {
            let raw = r#"{"rsp_cd":"00000","fixture":"bt147 finality"}"#;
            crate::candle_provenance::attribute_with(
                &root,
                &c,
                &bars,
                "D",
                vec![crate::candle_ingestion::ProviderProof {
                    provider: "kis".into(),
                    endpoint_tr: "FHKST03010100".into(),
                    request_date_start: "20261020".into(),
                    request_date_end: "20261023".into(),
                    request_hash: sha(b"bt147 finality query"),
                    raw_response: raw.into(),
                    response_hash: sha(raw.as_bytes()),
                    response_at: "2026-10-26T11:10:00Z".into(),
                    end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
                    ..Default::default()
                }],
            )
            .unwrap()
        };
        assert_eq!(
            rows.iter().map(|row| row.proof_id.clone()).collect::<BTreeSet<_>>().len(),
            1
        );
        merge(
            &permit,
            &root,
            &path,
            rows.clone(),
            "D",
            MergeMode::KisAfterLegacy,
        )
        .unwrap();
        let merged = merged_rows(&root, &path, rows.clone(), "D", MergeMode::Upsert).unwrap();
        assert_eq!(merged.len(), 3);
        assert!(merged.iter().all(|row| row.source == "kis"));

        let mut cache = ProofFinalityCache::new();
        for row in &rows {
            let fresh = kis_row_finality(&root, "krx", "D", row).unwrap();
            let cached = cache.kis_row_finality(&root, "krx", "D", row).unwrap();
            assert_eq!(fresh, Some(true));
            assert_eq!(cached, fresh);
        }
        assert_eq!(cache.proofs.len(), 1, "shared proof must decode once");
        let decisions = cache.boundary_decisions.len();
        for row in &rows {
            assert_eq!(
                cache.kis_row_finality(&root, "krx", "D", row).unwrap(),
                Some(true)
            );
        }
        assert_eq!(
            cache.boundary_decisions.len(),
            decisions,
            "repeated rows reuse cached boundary decisions"
        );

        let mismatched: Vec<Row> = rows
            .iter()
            .map(|row| {
                let mut changed = row.clone();
                if changed.candle.ts == F2_DAY + 86_400 {
                    changed.candle.close += 5.0;
                    changed.seal();
                }
                changed
            })
            .collect();
        let error = merged_rows(&root, &path, mismatched, "D", MergeMode::Upsert).unwrap_err();
        assert!(
            error.to_string().contains("basis_mismatch"),
            "cached finality must preserve basis mismatch refusal: {error:#}"
        );
    }
}

#[cfg(test)]
mod bt147_staged_encode_tests {
    use super::*;

    fn rows_3500() -> Vec<Row> {
        (0..3500)
            .map(|index| {
                let ts = 1_577_836_800 + index as i64 * 86_400;
                let mut row = Row::legacy(crate::candle::Candle::new(
                    ts,
                    100.0 + index as f64 * 0.125,
                    101.5,
                    98.25,
                    100.75,
                    123.0 + index as f64,
                ));
                if index == 0 {
                    row.source = "ls".into();
                    row.price_basis = "adjusted".into();
                    row.proof_id = "a".repeat(64);
                    row.seal();
                }
                row
            })
            .collect()
    }

    #[test]
    fn bt147_direct_row_encode_matches_and_verify_staged_detects_differences() {
        let rows = rows_3500();
        let expected: String = rows.iter().map(Row::encode).collect();
        assert_eq!(encode_rows(&rows), expected);

        let root_dir = crate::test_temp::TestTempDir::new("bt147-staged-3500");
        let root = root_dir.as_str().to_owned();
        let path = root_dir.join("staged.tmp");
        fs::write(&path, expected.as_bytes()).unwrap();
        let expected_sha = sha(expected.as_bytes());
        let mut checked =
            crate::candle_authority::Rows::open(&root, &path, &expected_sha).unwrap();
        verify_staged_csv_rows(&mut checked, &rows).unwrap();

        let mutations: [(&str, Box<dyn Fn(&mut Vec<Row>)>); 7] = [
            ("timestamp", Box::new(|r| r[0].candle.ts += 1)),
            (
                "open-bits",
                Box::new(|r| {
                    r[0].candle.open =
                        f64::from_bits(r[0].candle.open.to_bits() ^ 1);
                }),
            ),
            ("source", Box::new(|r| r[0].source = "kis".into())),
            (
                "price_basis",
                Box::new(|r| r[0].price_basis = "other".into()),
            ),
            ("proof_id", Box::new(|r| r[0].proof_id = "b".repeat(64))),
            ("row_hash", Box::new(|r| r[0].row_hash = "c".repeat(64))),
            ("volume", Box::new(|r| r[100].candle.volume += 0.5)),
        ];
        for (label, mutate) in mutations {
            let mut changed = rows.clone();
            mutate(&mut changed);
            let mut checked =
                crate::candle_authority::Rows::open(&root, &path, &expected_sha).unwrap();
            let error = verify_staged_csv_rows(&mut checked, &changed).unwrap_err();
            assert!(
                error.to_string().contains("staged row differs from input"),
                "{label}: {error:#}"
            );
        }
        let mut extra = rows.clone();
        extra.push(Row::legacy(crate::candle::Candle::new(
            1_900_000_000, 1.0, 2.0, 0.5, 1.5, 1.0,
        )));
        let mut checked =
            crate::candle_authority::Rows::open(&root, &path, &expected_sha).unwrap();
        let error = verify_staged_csv_rows(&mut checked, &extra).unwrap_err();
        assert!(
            error.to_string().contains("staged row count mismatch"),
            "{error:#}"
        );
    }
}
