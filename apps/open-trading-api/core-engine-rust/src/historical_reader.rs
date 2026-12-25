//! N7-D: Readers accept legacy six-column and v2 ten-column rows before writer
//! rollout; dropping v2 rows would silently turn valid history into store misses.
//! Shared historical candle-store reader and typed store-miss contract (Track E1).
//!
//! P4b makes this module the provider-neutral boundary for confirmed historical
//! reads: it reads a checked filesystem series and emits a durable-domain
//! [`BackfillRequest`] through a caller-supplied sink when coverage is absent.
//! It never owns a broker client, so a store miss cannot become an implicit
//! historical REST call. Specialized readers reuse [`submit_store_miss`] after
//! applying their own aggregation/session coverage rules.
//!
//! Rejected designs: returning an empty vector (absence becomes valid data),
//! calling LS/KIS/Toss from the reader (breaks the single-writer boundary), and
//! deriving paths with permissive fallback probing (can cross asset/session axes).
//! N7-F performance fix: confirmed history may be reused only with an exact
//! physical-axis/view proof, a covering requested range, an unchanged canonical
//! directory commit generation and unchanged session/format contracts. The directory generation is frozen once
//! per evaluation snapshot: canonical CSV replacement and recovery-marker
//! creation both use entries in that directory, while per-symbol `stat` would
//! recreate the regression. TTL/non-empty/latest-label caches were rejected.
//! The live feed is outside this cache and is revalidated on every evaluation.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::candle::Candle;

#[cfg(test)]
thread_local! {
    static PROOF_IO_COUNTERS: std::cell::Cell<Option<(u64, u64)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn proof_io_reset() {
    PROOF_IO_COUNTERS.with(|counters| counters.set(Some((0, 0))));
}

#[cfg(test)]
pub(crate) fn proof_io_take() -> (u64, u64) {
    PROOF_IO_COUNTERS.with(|counters| counters.replace(None).unwrap())
}

#[cfg(test)]
fn record_file_read(bytes: usize) {
    PROOF_IO_COUNTERS.with(|counters| {
        if let Some((read_bytes, hashes)) = counters.get() {
            counters.set(Some((read_bytes + bytes as u64, hashes)));
        }
    });
}

#[cfg(test)]
fn record_hash() {
    PROOF_IO_COUNTERS.with(|counters| {
        if let Some((read_bytes, hashes)) = counters.get() {
            counters.set(Some((read_bytes, hashes + 1)));
        }
    });
}

const SEED_MANIFEST: &str = include_str!("../../contracts/candle-ingestion-seed-manifest.json");

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    EquityKr,
    EquityUs,
    IndexKr,
    IndexUs,
    DerivativeKr,
    DerivativeOverseas,
    BondSecurity,
    BondYieldIndicator,
}

impl AssetClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EquityKr => "equity_kr",
            Self::EquityUs => "equity_us",
            Self::IndexKr => "index_kr",
            Self::IndexUs => "index_us",
            Self::DerivativeKr => "derivative_kr",
            Self::DerivativeOverseas => "derivative_overseas",
            Self::BondSecurity => "bond_security",
            Self::BondYieldIndicator => "bond_yield_indicator",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestSource {
    ConsumerStoreMiss,
    UserRegistration,
    SeedManifest,
    ContractRoll,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
pub struct HistoricalKey {
    pub asset: AssetClass,
    pub market: String,
    pub symbol: String,
    pub timeframe: String,
    /// `us_by_id_v1` physical security key. `None` keeps the pre-migration
    /// `{symbol}.csv` coordinate byte for byte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_id: Option<String>,
    /// Identity-map revision that produced `physical_id`; a bump invalidates
    /// caches, proofs and pending queue entries for the same ticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_map_revision: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileGeneration {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    ctime_seconds: i64,
    #[cfg(unix)]
    ctime_nanoseconds: i64,
}

impl FileGeneration {
    fn required(path: &Path, label: &str) -> Result<Self, String> {
        let metadata = std::fs::metadata(path)
            .map_err(|error| format!("historical_cache_proof: {label}: {error}"))?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            ctime_seconds: metadata.ctime(),
            #[cfg(unix)]
            ctime_nanoseconds: metadata.ctime_nsec(),
        })
    }

}

/// `us_by_id_v1` layout and identity-map evidence. Captured only when the
/// layout marker is present, so the pre-migration legacy store keeps its exact
/// proof inputs. A missing/corrupt map fails the capture closed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct UsIdentityEvidence {
    layout_marker: FileGeneration,
    identity_map: FileGeneration,
    revision: u64,
}

/// Cache identity of the shipped session/format contracts. Calendar ledgers,
/// frozen history and row proofs are not prerequisites for stored candle reads.
/// Directory/file generations below still invalidate changed canonical data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistoricalAuthorityProof {
    contract_dir: PathBuf,
    candle_slot_contract: FileGeneration,
    domestic_session_contract: FileGeneration,
    us_session_contract: FileGeneration,
    candle_slot_fixtures: FileGeneration,
    us_identity: Option<UsIdentityEvidence>,
}

impl HistoricalAuthorityProof {
    pub(crate) fn capture(data_root: &str) -> Result<Self, String> {
        let contract_dir = crate::calendar_contract::contract_dir();
        Ok(Self {
            candle_slot_contract: FileGeneration::required(
                &contract_dir.join("candle-slot-contract.json"),
                "candle-slot contract",
            )?,
            domestic_session_contract: FileGeneration::required(
                &contract_dir.join("domestic-session-contract.json"),
                "domestic-session contract",
            )?,
            us_session_contract: FileGeneration::required(
                &contract_dir.join("us-session-contract.json"),
                "US-session contract",
            )?,
            candle_slot_fixtures: FileGeneration::required(
                &contract_dir.join("candle-slot-fixtures.json"),
                "candle-slot fixtures",
            )?,
            us_identity: capture_us_identity_evidence(data_root)?,
            contract_dir,
        })
    }
}

/// `ByIdV1` reads bind the layout marker and the identity-map generation
/// (file metadata plus the validated revision). A corrupt marker or a missing
/// map is a capture failure, never a silent legacy downgrade.
fn capture_us_identity_evidence(data_root: &str) -> Result<Option<UsIdentityEvidence>, String> {
    use crate::us_ticker_identity::coords;
    let marker_path = coords::layout_marker_path(data_root);
    match std::fs::symlink_metadata(&marker_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "{}: {}: {error}",
                coords::LAYOUT_CORRUPT,
                marker_path.display()
            ))
        }
        Ok(_) => {}
    }
    match coords::detect_layout(data_root).map_err(|error| format!("{error:#}"))? {
        coords::UsStoreLayout::ByIdV1 { .. } => {}
        coords::UsStoreLayout::LegacyV0 | coords::UsStoreLayout::Empty => return Ok(None),
    }
    let layout_marker = FileGeneration::required(&marker_path, "US identity layout marker")
        .map_err(|_| format!("{}: {}", coords::LAYOUT_CORRUPT, marker_path.display()))?;
    let identity_dir = coords::identity_dir(data_root);
    let map_path = identity_dir.join("identity-map.json");
    let identity_map = FileGeneration::required(&map_path, "US identity map").map_err(|_| {
        format!("{}: {}", coords::MAP_UNAVAILABLE, map_path.display())
    })?;
    let revision = crate::us_ticker_identity::IdentityMapStore::new(&identity_dir)
        .load()
        .map_err(|error| format!("{error:#}"))?
        .revision();
    Ok(Some(UsIdentityEvidence {
        layout_marker,
        identity_map,
        revision,
    }))
}

/// One internally consistent evaluation view. Directory generations are loaded
/// lazily and at most once, so every symbol on the same physical axis observes
/// one canonical commit boundary for the cycle.
pub(crate) struct HistoricalReadSnapshot {
    authority: HistoricalAuthorityProof,
    directories: Mutex<HashMap<PathBuf, DirectoryGeneration>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DirectoryGeneration {
    filesystem: FileGeneration,
    process_commit: u64,
}

impl HistoricalReadSnapshot {
    pub(crate) fn new(authority: HistoricalAuthorityProof) -> Self {
        Self {
            authority,
            directories: Mutex::new(HashMap::new()),
        }
    }

    fn directory_generation(&self, path: &Path) -> Result<DirectoryGeneration, String> {
        if let Some(generation) = self.directories.lock().unwrap().get(path).cloned() {
            if generation.process_commit != crate::candle_wal::commit_generation(path) {
                return Err(
                    "historical_cache_proof: canonical store changed during evaluation".into(),
                );
            }
            return Ok(generation);
        }
        let process_commit = crate::candle_wal::commit_generation(path);
        let filesystem = FileGeneration::required(path, "canonical store directory")?;
        if process_commit != crate::candle_wal::commit_generation(path) {
            return Err("historical_cache_proof: canonical store changed during capture".into());
        }
        let generation = DirectoryGeneration {
            filesystem,
            process_commit,
        };
        self.directories
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), generation.clone());
        Ok(generation)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HistoricalCacheKey {
    physical: HistoricalKey,
    view: String,
}

/// Bytes charged to the candle budget for the per-entry metadata that outlives
/// the candle vector: the index entry, both cache-key copies (the map key and
/// the one owned by the eviction cleanup closure) with their heap strings, the
/// proof's path heap, the content hash string, and the cleanup closure's other
/// captures (`Weak` index handle and `WeakCandles`).
///
/// Out of scope: allocator rounding/headers and `HashMap` bucket/control-byte
/// overhead, which cannot be measured portably from here.
fn historical_entry_bookkeeping_bytes(
    cache_key: &HistoricalCacheKey,
    proof: &HistoricalStoreProof,
    content_sha256: &String,
) -> usize {
    let key_heap = cache_key
        .view
        .capacity()
        .saturating_add(cache_key.physical.market.capacity())
        .saturating_add(cache_key.physical.symbol.capacity())
        .saturating_add(cache_key.physical.timeframe.capacity())
        .saturating_add(
            cache_key
                .physical
                .physical_id
                .as_ref()
                .map_or(0, String::capacity),
        );
    let key_structs = std::mem::size_of::<HistoricalCacheKey>().saturating_mul(2);
    let cleanup_captures = std::mem::size_of::<std::sync::Weak<()>>()
        .saturating_add(std::mem::size_of::<crate::candle_cache_budget::WeakCandles>());
    std::mem::size_of::<HistoricalCacheEntry>()
        .saturating_add(key_structs)
        .saturating_add(key_heap.saturating_mul(2))
        .saturating_add(proof.authority.contract_dir.capacity())
        .saturating_add(content_sha256.capacity())
        .saturating_add(cleanup_captures)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HistoricalStoreProof {
    authority: HistoricalAuthorityProof,
    directory: DirectoryGeneration,
    file: FileGeneration,
}

impl HistoricalStoreProof {
    fn capture(
        data_root: &str,
        key: &HistoricalKey,
        snapshot: &HistoricalReadSnapshot,
    ) -> Result<Self, String> {
        let path = key
            .store_path(data_root)
            .map_err(|error| error.to_string())?;
        let directory = path
            .parent()
            .ok_or_else(|| "historical_cache_proof: canonical parent unavailable".to_string())?;
        Ok(Self {
            directory: snapshot.directory_generation(directory)?,
            authority: snapshot.authority.clone(),
            file: FileGeneration::required(&path, "canonical candle file")?,
        })
    }
}

/// N13-R3d: physical generation of one proof-bearing load. A derived
/// in-memory cache (the auxiliary series layer of `EngineState.candles`)
/// stores it with its value; [`Self::is_current`] recaptures only
/// metadata, directory commit generation and WAL readability, so a hit never
/// rereads or hashes the historical CSV (N13 §7.12). Any mismatch or capture
/// error is a miss that returns to the canonical `load_required` path, which
/// owns the typed error (recovery conflict, deletion, invalid rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistoricalGeneration {
    data_root: String,
    physical: HistoricalKey,
    proof: HistoricalStoreProof,
}

impl HistoricalGeneration {
    /// Canonical store file whose generation this is.
    pub(crate) fn store_path(&self) -> Option<PathBuf> {
        self.physical.store_path(&self.data_root).ok()
    }

    /// Bytes owned by one boxed copy: the inline layout plus its heap strings
    /// (data root, physical key components, contract directory path).
    pub(crate) fn owned_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            .saturating_add(self.data_root.capacity())
            .saturating_add(self.physical.market.capacity())
            .saturating_add(self.physical.symbol.capacity())
            .saturating_add(self.physical.timeframe.capacity())
            .saturating_add(
                self.physical
                    .physical_id
                    .as_ref()
                    .map_or(0, String::capacity),
            )
            .saturating_add(self.proof.authority.contract_dir.capacity())
    }

    pub(crate) fn is_current(&self) -> bool {
        let Some(path) = self.store_path() else { return false; };
        let Ok(c) = crate::candle_wal::coordinate(&self.data_root, &path) else { return false; };
        if crate::candle_wal::check_recovery_state(&self.data_root, &c).is_err() { return false; }
        let Ok(authority) = HistoricalAuthorityProof::capture(&self.data_root) else {
            return false;
        };
        let snapshot = HistoricalReadSnapshot::new(authority);
        HistoricalStoreProof::capture(&self.data_root, &self.physical, &snapshot)
            .is_ok_and(|current| current == self.proof)
    }
}

#[derive(Clone)]
struct HistoricalCacheEntry {
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    proof: HistoricalStoreProof,
    candles: crate::candle_cache_budget::WeakCandles,
    content_sha256: String,
}

impl HistoricalCacheEntry {
    fn covers(&self, required_start_ts: Option<i64>, required_end_ts: Option<i64>) -> bool {
        let covers_start = match (self.required_start_ts, required_start_ts) {
            (None, None) => true,
            (Some(cached), Some(required)) => cached <= required,
            _ => false,
        };
        let covers_end = match (self.required_end_ts, required_end_ts) {
            (None, None) => true,
            (Some(cached), Some(required)) => cached >= required,
            _ => false,
        };
        covers_start && covers_end
    }
}

#[derive(Default)]
struct HistoricalCacheState {
    entries: HashMap<HistoricalCacheKey, HistoricalCacheEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HistoricalCacheMetrics {
    pub retained_bytes: usize,
    pub pinned_evicted_bytes: usize,
    pub entries: usize,
    pub evictions: u64,
    pub rejections: u64,
}

#[derive(Clone)]
pub(crate) struct HistoricalCandleCache {
    inner: Arc<Mutex<HistoricalCacheState>>,
    budget: crate::candle_cache_budget::SharedCandleBudget,
}

impl HistoricalCandleCache {
    pub(crate) fn new() -> Self {
        Self::with_budget(crate::candle_cache_budget::SharedCandleBudget::new())
    }

    pub(crate) fn with_budget(budget: crate::candle_cache_budget::SharedCandleBudget) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HistoricalCacheState::default())),
            budget,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn load_required(
        &self,
        data_root: &str,
        physical: HistoricalKey,
        view: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        snapshot: &HistoricalReadSnapshot,
        loader: impl FnOnce() -> Result<Vec<Candle>, String>,
    ) -> Result<crate::candle_cache_budget::PinnedCandles, HistoricalCacheLoadError> {
        self.load_required_with_scope(
            data_root,
            physical,
            view,
            required_start_ts,
            required_end_ts,
            snapshot,
            loader,
            ReadRetryScope::Internal,
        )
    }

    /// HTTP route variant using the gateway-safe retry budget (`20s`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn load_required_http(
        &self,
        data_root: &str,
        physical: HistoricalKey,
        view: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        snapshot: &HistoricalReadSnapshot,
        loader: impl FnOnce() -> Result<Vec<Candle>, String>,
    ) -> Result<crate::candle_cache_budget::PinnedCandles, HistoricalCacheLoadError> {
        self.load_required_with_scope(
            data_root,
            physical,
            view,
            required_start_ts,
            required_end_ts,
            snapshot,
            loader,
            ReadRetryScope::Http,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn load_required_with_scope(
        &self,
        data_root: &str,
        physical: HistoricalKey,
        view: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        snapshot: &HistoricalReadSnapshot,
        loader: impl FnOnce() -> Result<Vec<Candle>, String>,
        scope: ReadRetryScope,
    ) -> Result<crate::candle_cache_budget::PinnedCandles, HistoricalCacheLoadError> {
        self.load_required_with_generation_scope(
            data_root,
            physical,
            view,
            required_start_ts,
            required_end_ts,
            snapshot,
            loader,
            scope,
        )
        .map(|(candles, _)| candles)
    }

    /// Same contract as [`Self::load_required`], also returning the physical
    /// generation that produced the returned candles (the warm entry's proof or
    /// the post-load proof). Derived in-memory caches keep it beside their
    /// value so a later hit is revalidated by metadata/WAL comparison only.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn load_required_with_generation(
        &self,
        data_root: &str,
        physical: HistoricalKey,
        view: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        snapshot: &HistoricalReadSnapshot,
        loader: impl FnOnce() -> Result<Vec<Candle>, String>,
    ) -> Result<
        (
            crate::candle_cache_budget::PinnedCandles,
            HistoricalGeneration,
        ),
        HistoricalCacheLoadError,
    > {
        self.load_required_with_generation_scope(
            data_root,
            physical,
            view,
            required_start_ts,
            required_end_ts,
            snapshot,
            loader,
            ReadRetryScope::Internal,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn load_required_with_generation_scope(
        &self,
        data_root: &str,
        physical: HistoricalKey,
        view: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        snapshot: &HistoricalReadSnapshot,
        loader: impl FnOnce() -> Result<Vec<Candle>, String>,
        scope: ReadRetryScope,
    ) -> Result<
        (
            crate::candle_cache_budget::PinnedCandles,
            HistoricalGeneration,
        ),
        HistoricalCacheLoadError,
    > {
        // One retry budget covers the recovery precheck and the loader (which
        // may read the store again) so nested waits cannot exceed the scope
        // limit (HTTP 20s stays below the 30s gateway proxy timeout).
        let _retry_deadline = RetryDeadlineGuard::enter(scope);
        crate::candle_trash::require_visible(data_root, physical.asset.as_str(), &physical.symbol)
            .map_err(HistoricalCacheLoadError::Source)?;
        let cache_key = HistoricalCacheKey {
            physical: physical.clone(),
            view: view.to_string(),
        };
        let path = physical
            .store_path(data_root)
            .map_err(|error| HistoricalCacheLoadError::Source(error.to_string()))?;
        let c = crate::candle_wal::coordinate(data_root, &path)
            .map_err(|e| HistoricalCacheLoadError::Source(e.to_string()))?;
        retry_transient_read(data_root, &path, scope, || {
            crate::candle_wal::check_recovery_state(data_root, &c)
        })
        .map_err(|e| {
            if crate::candle_wal::is_transient_read_contention(&e) {
                HistoricalCacheLoadError::TransientBusy(format!("{e:#}"))
            } else {
                HistoricalCacheLoadError::Source(e.to_string())
            }
        })?;
        let before = HistoricalStoreProof::capture(data_root, &physical, snapshot);
        let indexed = self.inner.lock().unwrap().entries.get(&cache_key).cloned();
        if let Ok(proof) = &before {
            let cached = indexed
                .as_ref()
                .filter(|entry| {
                    entry.proof == *proof && entry.covers(required_start_ts, required_end_ts)
                })
                .cloned();
            if let Some(cached) = cached {
                debug_assert_eq!(cached.content_sha256.len(), 64);
                if let Some(candles) = self.budget.pin(&cached.candles) {
                    let generation = HistoricalGeneration {
                        data_root: data_root.to_string(),
                        physical,
                        proof: cached.proof,
                    };
                    return Ok((candles, generation));
                }
            }
        }
        let stale = indexed.and_then(|indexed| {
            let mut state = self.inner.lock().unwrap();
            let unchanged = state
                .entries
                .get(&cache_key)
                .is_some_and(|current| current.candles.same_allocation(&indexed.candles));
            unchanged
                .then(|| state.entries.remove(&cache_key))
                .flatten()
        });
        if let Some(stale) = stale {
            self.budget.remove(&stale.candles);
        }
        let candles = loader().map_err(HistoricalCacheLoadError::Source)?;
        // `read_to_string`/`read_range` hold one inode while parsing, so an
        // atomic rename cannot mix generations. This cycle deliberately keeps
        // its frozen directory snapshot; the next cycle sees the new commit.
        let after = HistoricalStoreProof::capture(data_root, &physical, snapshot)
            .map_err(HistoricalCacheLoadError::Source)?;
        if before.as_ref().is_ok_and(|proof| proof != &after) {
            return Err(HistoricalCacheLoadError::Source(
                "historical_cache_proof: canonical file changed during load".into(),
            ));
        }
        let content_sha256 = std::fs::read(&path)
            .map(|bytes| {
                #[cfg(test)]
                {
                    record_file_read(bytes.len());
                    record_hash();
                }
                crate::util::sha256_hex(&bytes)
            })
            .map_err(|error| {
                HistoricalCacheLoadError::Source(format!(
                    "historical_cache_proof: content hash: {error}"
                ))
            })?;
        if HistoricalStoreProof::capture(data_root, &physical, snapshot)
            .map_err(HistoricalCacheLoadError::Source)?
            != after
        {
            return Err(HistoricalCacheLoadError::Source(
                "historical_cache_proof: canonical file changed during hash".into(),
            ));
        }
        let bookkeeping_bytes =
            historical_entry_bookkeeping_bytes(&cache_key, &after, &content_sha256);
        let pinned = self
            .budget
            .admit(candles, bookkeeping_bytes)
            .map_err(HistoricalCacheLoadError::Budget)?;
        let weak = pinned.downgrade();
        let generation = HistoricalGeneration {
            data_root: data_root.to_string(),
            physical,
            proof: after.clone(),
        };
        let replaced = self.inner.lock().unwrap().entries.insert(
            cache_key.clone(),
            HistoricalCacheEntry {
                required_start_ts,
                required_end_ts,
                proof: after,
                candles: weak.clone(),
                content_sha256,
            },
        );
        if let Some(replaced) = replaced {
            self.budget.remove(&replaced.candles);
        }
        let entries = Arc::downgrade(&self.inner);
        let indexed = weak.clone();
        self.budget.register_index_cleanup(&weak, move || {
            let Some(entries) = entries.upgrade() else {
                return;
            };
            let mut state = entries.lock().unwrap();
            if state
                .entries
                .get(&cache_key)
                .is_some_and(|current| current.candles.same_allocation(&indexed))
            {
                state.entries.remove(&cache_key);
            }
        });
        Ok((pinned, generation))
    }

    pub(crate) fn metrics(&self) -> HistoricalCacheMetrics {
        let state = self.inner.lock().unwrap();
        let budget = self.budget.metrics();
        HistoricalCacheMetrics {
            retained_bytes: budget.charged_bytes,
            pinned_evicted_bytes: budget.pinned_evicted_bytes,
            entries: state.entries.len(),
            evictions: budget.evictions,
            rejections: budget.rejections,
        }
    }

    #[allow(dead_code)] // Used by the standalone N13-F4 release harness.
    pub(crate) fn index_entries(&self) -> usize {
        self.inner.lock().unwrap().entries.len()
    }
}

impl Default for HistoricalCandleCache {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub(crate) enum HistoricalCacheLoadError {
    Source(String),
    TransientBusy(String),
    Budget(crate::candle_cache_budget::CacheBudgetError),
}

impl fmt::Display for HistoricalCacheLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => formatter.write_str(error),
            Self::TransientBusy(error) => formatter.write_str(error),
            Self::Budget(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for HistoricalCacheLoadError {}

impl HistoricalKey {
    pub fn idempotency_key(&self) -> String {
        let base = format!(
            "{}:{}:{}:{}",
            self.asset.as_str(),
            self.market.trim().to_ascii_lowercase(),
            self.symbol.trim().to_ascii_uppercase(),
            normalize_timeframe(&self.timeframe),
        );
        match &self.physical_id {
            // Two lives of one ticker, or a post-conflict revision bump, must
            // never share a cache/backfill identity.
            Some(physical_id) => format!(
                "{base}:id={physical_id}:rev={}",
                self.identity_map_revision.unwrap_or(0)
            ),
            None => base,
        }
    }

    pub fn store_path(&self, data_root: &str) -> Result<PathBuf, HistoricalReadError> {
        if self.asset == AssetClass::EquityUs {
            if let Some(physical_id) = &self.physical_id {
                let key: crate::us_ticker_identity::UsSecurityKey = physical_id
                    .parse()
                    .map_err(|_| HistoricalReadError::UnsafeComponent(physical_id.clone()))?;
                let timeframe = normalize_timeframe(&self.timeframe);
                return crate::us_ticker_identity::coords::by_id_csv_path(
                    data_root,
                    &timeframe,
                    &key,
                )
                .map_err(|error| HistoricalReadError::UnsafeComponent(error.to_string()));
            }
        }
        let market = safe_component(&self.market)?;
        let symbol = safe_component(&self.symbol)?;
        let timeframe = safe_component(&normalize_timeframe(&self.timeframe))?;
        let base = Path::new(data_root).join("candle-store");
        let path = match self.asset {
            AssetClass::EquityKr | AssetClass::EquityUs => base
                .join(market)
                .join(timeframe)
                .join(format!("{symbol}.csv")),
            AssetClass::IndexKr | AssetClass::IndexUs => base
                .join("index")
                .join(market)
                .join(timeframe)
                .join(format!("{symbol}.csv")),
            AssetClass::DerivativeKr | AssetClass::DerivativeOverseas => base
                .join("derivatives")
                .join(market)
                .join(timeframe)
                .join(format!("{symbol}.csv")),
            AssetClass::BondSecurity | AssetClass::BondYieldIndicator => base
                .join("bonds")
                .join(self.asset.as_str())
                .join(market)
                .join(timeframe)
                .join(format!("{symbol}.csv")),
        };
        Ok(path)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BackfillRequest {
    pub key: HistoricalKey,
    pub source: RequestSource,
    pub required_start_ts: Option<i64>,
    pub required_end_ts: Option<i64>,
    pub idempotency_key: String,
}

pub trait BackfillSink {
    fn submit(&self, request: BackfillRequest) -> Result<(), String>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum HistoricalReadError {
    UnsafeComponent(String),
    StoreMiss(Box<BackfillRequest>),
    InvalidStore {
        path: PathBuf,
        line: usize,
        reason: String,
    },
    TransientBusy {
        path: PathBuf,
        reason: String,
    },
    RequestRejected(String),
}

impl fmt::Display for HistoricalReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsafeComponent(value) => write!(f, "unsafe candle-store component {value:?}"),
            Self::StoreMiss(request) => {
                write!(f, "candle-store miss {}", request.idempotency_key)
            }
            Self::InvalidStore { path, line, reason } => {
                write!(
                    f,
                    "invalid candle-store row {}:{line}: {reason}",
                    path.display()
                )
            }
            Self::TransientBusy { path, reason } => {
                write!(f, "transient candle-store contention {}: {reason}", path.display())
            }
            Self::RequestRejected(reason) => write!(f, "backfill request rejected: {reason}"),
        }
    }
}

impl std::error::Error for HistoricalReadError {}

fn read_required_with_scope(
    data_root: &str,
    key: HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    sink: &dyn BackfillSink,
    scope: ReadRetryScope,
) -> Result<Vec<Candle>, HistoricalReadError> {
    read_required_inner(
        data_root,
        key,
        required_start_ts,
        required_end_ts,
        Some(sink),
        false,
        scope,
    )
}

#[allow(dead_code)]
pub fn read_required(
    data_root: &str,
    key: HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    sink: &dyn BackfillSink,
) -> Result<Vec<Candle>, HistoricalReadError> {
    read_required_with_scope(
        data_root,
        key,
        required_start_ts,
        required_end_ts,
        sink,
        ReadRetryScope::Internal,
    )
}

/// HTTP route variant using the gateway-safe retry budget (`20s`).
pub(crate) fn read_required_http(
    data_root: &str,
    key: HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    sink: &dyn BackfillSink,
) -> Result<Vec<Candle>, HistoricalReadError> {
    read_required_with_scope(
        data_root,
        key,
        required_start_ts,
        required_end_ts,
        sink,
        ReadRetryScope::Http,
    )
}

/// Consumers of canonical provider rows retain the v2 codec's provenance/hash validation.
/// Other historical consumers keep their existing six/ten-column interpretation.
pub(crate) fn read_required_verified(
    data_root: &str,
    key: HistoricalKey,
    sink: &dyn BackfillSink,
) -> Result<Vec<Candle>, HistoricalReadError> {
    read_required_inner(
        data_root,
        key,
        None,
        None,
        Some(sink),
        true,
        ReadRetryScope::Internal,
    )
}

/// Read-only optional input: only an actual missing/empty file is None. The
/// canonical WAL, I/O, row and timestamp checks remain exactly the same.
pub(crate) fn read_optional(
    data_root: &str, key: HistoricalKey, verify_v2_codec: bool,
) -> Result<Option<Vec<Candle>>, HistoricalReadError> {
    match read_required_inner(
        data_root,
        key,
        None,
        None,
        None,
        verify_v2_codec,
        ReadRetryScope::Internal,
    ) {
        Ok(rows) => Ok(Some(rows)),
        Err(HistoricalReadError::StoreMiss(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Internal reads (backtest, benchmark, data loader) may wait up to 30s.
/// Under load 30+ a single active commit was observed lasting up to ~6.3s
/// and a whole contended read up to ~8.4s; failing committed history as
/// `TransientBusy` is worse than waiting, while waiting holds no locks and
/// aborts immediately on shutdown.
pub(crate) const TRANSIENT_READ_RETRY_LIMIT_INTERNAL: std::time::Duration =
    std::time::Duration::from_secs(30);
/// HTTP reads must return before api-gateway's 30s proxy timeout (otherwise
/// the retryable 503 turns into a 502). 20s leaves margin and still covers
/// the observed ~8.4s contended read.
pub(crate) const TRANSIENT_READ_RETRY_LIMIT_HTTP: std::time::Duration =
    std::time::Duration::from_secs(20);
const TRANSIENT_READ_BACKOFF_MIN: std::time::Duration =
    std::time::Duration::from_millis(10);
const TRANSIENT_READ_BACKOFF_MAX: std::time::Duration =
    std::time::Duration::from_millis(200);
const TRANSIENT_READ_SHUTDOWN_POLL: std::time::Duration =
    std::time::Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadRetryScope {
    Internal,
    Http,
}

impl ReadRetryScope {
    fn index(self) -> usize {
        match self {
            Self::Internal => 0,
            Self::Http => 1,
        }
    }

    const fn base_limit(self) -> std::time::Duration {
        match self {
            Self::Internal => TRANSIENT_READ_RETRY_LIMIT_INTERNAL,
            Self::Http => TRANSIENT_READ_RETRY_LIMIT_HTTP,
        }
    }
}

#[cfg(test)]
thread_local! {
    static INJECTED_RETRY_LIMITS: std::cell::Cell<Option<[std::time::Duration; 2]>> =
        const { std::cell::Cell::new(None) };
}

fn retry_limit(scope: ReadRetryScope) -> std::time::Duration {
    #[cfg(test)]
    if let Some(limits) = INJECTED_RETRY_LIMITS.with(std::cell::Cell::get) {
        return limits[scope.index()];
    }
    scope.base_limit()
}

/// Test-only short limit injection per read path so limit tests never wait
/// the production 30s/20s budgets.
#[cfg(test)]
pub(crate) fn with_retry_limits<R>(
    internal: std::time::Duration,
    http: std::time::Duration,
    f: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<[std::time::Duration; 2]>);
    impl Drop for Restore {
        fn drop(&mut self) {
            INJECTED_RETRY_LIMITS.with(|slot| slot.set(self.0));
        }
    }
    let previous = INJECTED_RETRY_LIMITS.with(|slot| slot.replace(Some([internal, http])));
    let _restore = Restore(previous);
    f()
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) struct RetryLimitCarry(Option<[std::time::Duration; 2]>);

#[cfg(test)]
pub(crate) fn retry_limits_for_blocking() -> RetryLimitCarry {
    RetryLimitCarry(INJECTED_RETRY_LIMITS.with(std::cell::Cell::get))
}

#[cfg(test)]
impl RetryLimitCarry {
    pub(crate) fn apply<R>(self, f: impl FnOnce() -> R) -> R {
        struct Restore(Option<[std::time::Duration; 2]>);
        impl Drop for Restore {
            fn drop(&mut self) {
                INJECTED_RETRY_LIMITS.with(|slot| slot.set(self.0));
            }
        }
        let previous = INJECTED_RETRY_LIMITS.with(|slot| slot.replace(self.0));
        let _restore = Restore(previous);
        f()
    }
}

thread_local! {
    static ACTIVE_RETRY_DEADLINE: std::cell::Cell<Option<std::time::Instant>> =
        const { std::cell::Cell::new(None) };
}

fn active_retry_deadline() -> Option<std::time::Instant> {
    ACTIVE_RETRY_DEADLINE.with(std::cell::Cell::get)
}

/// Installs one shared deadline for nested retry scopes so prechecks and
/// loaders cannot each start a fresh budget.
struct RetryDeadlineGuard {
    previous: Option<std::time::Instant>,
}

impl RetryDeadlineGuard {
    fn enter(scope: ReadRetryScope) -> Self {
        let fresh = std::time::Instant::now() + retry_limit(scope);
        let previous = ACTIVE_RETRY_DEADLINE.with(|slot| {
            let current = slot.get();
            let chosen = current.map_or(fresh, |active| active.min(fresh));
            slot.set(Some(chosen));
            current
        });
        Self { previous }
    }
}

impl Drop for RetryDeadlineGuard {
    fn drop(&mut self) {
        ACTIVE_RETRY_DEADLINE.with(|slot| slot.set(self.previous));
    }
}

fn transient_busy(path: &Path, error: &anyhow::Error) -> HistoricalReadError {
    HistoricalReadError::TransientBusy {
        path: path.to_path_buf(),
        reason: format!("{error:#}"),
    }
}

/// Event-based wait for an active same-coordinate commit, otherwise bounded
/// backoff (10ms -> 200ms). No parser, generation, writer or CSV lock is held
/// while waiting. Shutdown wakes either path promptly.
fn wait_transient_read_retry(
    data_root: &str,
    coordinate: Option<&str>,
    deadline: std::time::Instant,
    backoff: std::time::Duration,
) -> bool {
    use std::time::Instant;
    if crate::candle_store::collection_gate::is_shutting_down(data_root) {
        return true;
    }
    if let Some(coordinate) = coordinate {
        if let Ok(owner) = crate::series_ledger_store::StoreHandle::for_registered_root(
            Path::new(data_root),
        ) {
            if owner.is_commit_active(coordinate) {
                loop {
                    if crate::candle_store::collection_gate::is_shutting_down(data_root) {
                        return true;
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return false;
                    }
                    let cleared = owner.wait_active_commit_clear(
                        coordinate,
                        remaining.min(TRANSIENT_READ_SHUTDOWN_POLL),
                    );
                    if crate::candle_store::collection_gate::is_shutting_down(data_root) {
                        return true;
                    }
                    if cleared {
                        return false;
                    }
                }
            }
        }
    }
    let mut left = backoff.min(deadline.saturating_duration_since(Instant::now()));
    while !left.is_zero() {
        if crate::candle_store::collection_gate::is_shutting_down(data_root) {
            return true;
        }
        let chunk = left.min(TRANSIENT_READ_SHUTDOWN_POLL);
        std::thread::sleep(chunk);
        left = left.saturating_sub(chunk);
    }
    crate::candle_store::collection_gate::is_shutting_down(data_root)
}

fn retry_transient_read<T>(
    data_root: &str,
    path: &Path,
    scope: ReadRetryScope,
    mut attempt: impl FnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    use std::time::Instant;
    let coordinate = crate::candle_wal::coordinate(data_root, path).ok();
    let fresh_deadline = Instant::now() + retry_limit(scope);
    let deadline = active_retry_deadline().map_or(fresh_deadline, |active| active.min(fresh_deadline));
    let mut backoff = TRANSIENT_READ_BACKOFF_MIN;
    loop {
        match attempt() {
            Ok(value) => return Ok(value),
            Err(error) if crate::candle_wal::is_transient_read_contention(&error) => {
                if crate::candle_store::collection_gate::is_shutting_down(data_root)
                    || Instant::now() >= deadline
                {
                    return Err(error);
                }
                let shutting_down = wait_transient_read_retry(
                    data_root,
                    coordinate.as_deref(),
                    deadline,
                    backoff,
                );
                if shutting_down || Instant::now() >= deadline {
                    return Err(error);
                }
                backoff = (backoff * 2).min(TRANSIENT_READ_BACKOFF_MAX);
            }
            Err(error) => return Err(error),
        }
    }
}

fn check_readable_with_retry(
    data_root: &str,
    path: &Path,
    scope: ReadRetryScope,
) -> Result<(), HistoricalReadError> {
    match retry_transient_read(data_root, path, scope, || {
        crate::candle_wal::check_readable_quick(path)
    }) {
        Ok(()) => Ok(()),
        Err(error) if crate::candle_wal::is_transient_read_contention(&error) => {
            Err(transient_busy(path, &error))
        }
        Err(error) => Err(HistoricalReadError::InvalidStore {
            path: path.to_path_buf(),
            line: 0,
            reason: format!("recovery_conflict: {error:#}"),
        }),
    }
}

fn read_required_inner(
    data_root: &str,
    key: HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    sink: Option<&dyn BackfillSink>,
    verify_v2_codec: bool,
    scope: ReadRetryScope,
) -> Result<Vec<Candle>, HistoricalReadError> {
    let path = key.store_path(data_root)?;
    crate::candle_trash::require_visible(data_root, key.asset.as_str(), &key.symbol)
        .map_err(|reason| HistoricalReadError::InvalidStore { path:path.clone(), line:0, reason })?;
    check_readable_with_retry(data_root, &path, scope)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => {
            #[cfg(test)]
            record_file_read(text.len());
            text
        }
        Ok(_) => return emit_store_miss(key, required_start_ts, required_end_ts, sink),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return emit_store_miss(key, required_start_ts, required_end_ts, sink);
        }
        Err(error) => return Err(HistoricalReadError::InvalidStore {
            path: path.clone(), line: 0, reason: error.to_string(),
        }),
    };
    let mut rows = Vec::new();
    let mut previous_ts = None;
    for (index, line) in text.lines().enumerate() {
        let candle = parse_row(line).map_err(|reason| HistoricalReadError::InvalidStore {
            path: path.clone(),
            line: index + 1,
            reason,
        })?;
        if verify_v2_codec && line.split(',').count() == 10 {
            crate::candle_csv::Row::parse(line).map_err(|error| {
                HistoricalReadError::InvalidStore {
                    path: path.clone(),
                    line: index + 1,
                    reason: error.to_string(),
                }
            })?;
        }
        if previous_ts.is_some_and(|previous| candle.ts <= previous) {
            return Err(HistoricalReadError::InvalidStore {
                path,
                line: index + 1,
                reason: "timestamp_not_strictly_increasing".to_string(),
            });
        }
        previous_ts = Some(candle.ts);
        rows.push(candle);
    }
    let covers_start =
        required_start_ts.is_none_or(|start| rows.first().is_some_and(|row| row.ts <= start));
    let covers_end = required_end_ts.is_none_or(|end| rows.last().is_some_and(|row| row.ts >= end));
    if !covers_start || !covers_end {
        return emit_store_miss(key, required_start_ts, required_end_ts, sink);
    }
    Ok(rows)
}

/// Submit the same typed request used by [`read_required`] after a consumer
/// with a specialized store reader (aggregation/session metadata, for example)
/// has proved that its requested range is not covered.  This is intentionally
/// only a queue-domain operation: it has no broker handle and cannot turn a
/// synchronous read into historical network I/O.
pub fn submit_store_miss(
    key: HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    sink: &dyn BackfillSink,
) -> Result<BackfillRequest, HistoricalReadError> {
    let request = BackfillRequest {
        idempotency_key: key.idempotency_key(),
        key,
        source: RequestSource::ConsumerStoreMiss,
        required_start_ts,
        required_end_ts,
    };
    sink.submit(request.clone())
        .map_err(HistoricalReadError::RequestRejected)?;
    Ok(request)
}

fn emit_store_miss(
    key: HistoricalKey, required_start_ts: Option<i64>, required_end_ts: Option<i64>,
    sink: Option<&dyn BackfillSink>,
) -> Result<Vec<Candle>, HistoricalReadError> {
    let request = if let Some(sink) = sink {
        submit_store_miss(key, required_start_ts, required_end_ts, sink)?
    } else {
        BackfillRequest { idempotency_key: key.idempotency_key(), key,
            source: RequestSource::ConsumerStoreMiss, required_start_ts, required_end_ts }
    };
    Err(HistoricalReadError::StoreMiss(Box::new(request)))
}

fn safe_component(raw: &str) -> Result<String, HistoricalReadError> {
    crate::util::safe_path_component(raw)
        .map(str::to_owned)
        .ok_or_else(|| HistoricalReadError::UnsafeComponent(raw.to_string()))
}

pub(crate) fn normalize_timeframe(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "d" | "1d" => "D".to_string(),
        "w" | "1w" => "W".to_string(),
        "m" | "1mo" => "M".to_string(),
        "y" | "1y" => "Y".to_string(),
        other => other.to_string(),
    }
}

fn parse_row(line: &str) -> Result<Candle, String> {
    let fields = line.split(',').collect::<Vec<_>>();
    if !matches!(fields.len(), 6 | 10) {
        return Err("invalid_shape".to_string());
    }
    let parse = |index: usize, name: &str| {
        fields[index]
            .parse::<f64>()
            .map_err(|_| format!("unparseable_{name}"))
    };
    let candle = Candle::new(
        fields[0]
            .parse::<i64>()
            .map_err(|_| "unparseable_timestamp".to_string())?,
        parse(1, "open")?,
        parse(2, "high")?,
        parse(3, "low")?,
        parse(4, "close")?,
        parse(5, "volume")?,
    );
    if candle.ts <= 0 {
        return Err("nonpositive_timestamp".to_string());
    }
    if ![
        candle.open,
        candle.high,
        candle.low,
        candle.close,
        candle.volume,
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Err("nonfinite_value".to_string());
    }
    if candle.open <= 0.0 || candle.high <= 0.0 || candle.low <= 0.0 || candle.close <= 0.0 {
        return Err("nonpositive_price".to_string());
    }
    if candle.volume < 0.0 {
        return Err("negative_volume".to_string());
    }
    if candle.volume > 0.0
        && (candle.low > candle.open.min(candle.close) || candle.open.max(candle.close) > candle.high)
    {
        return Err("ohlc_outside_range".to_string());
    }
    Ok(candle)
}

#[derive(Debug, Deserialize)]
pub struct SeedManifest {
    pub schema_version: u32,
    pub seeds: Vec<SeedEntry>,
}

#[derive(Debug, Deserialize)]
pub struct SeedEntry {
    pub asset: AssetClass,
    pub market: String,
    pub symbol: String,
    pub source: String,
    pub timeframes: Vec<String>,
    pub seed_depth_days: u32,
    #[allow(dead_code)]
    pub cadence: String,
    #[serde(default)]
    pub resolver: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub unsupported_timeframes: Vec<String>,
}

pub fn seed_manifest() -> Result<SeedManifest, serde_json::Error> {
    serde_json::from_str(SEED_MANIFEST)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };

    use super::*;

    #[derive(Default)]
    struct RecordingSink(Mutex<Vec<BackfillRequest>>);

    impl BackfillSink for RecordingSink {
        fn submit(&self, request: BackfillRequest) -> Result<(), String> {
            self.0.lock().unwrap().push(request);
            Ok(())
        }
    }

    fn key() -> HistoricalKey {
        HistoricalKey {
            asset: AssetClass::EquityKr,
            market: "krx".to_string(),
            symbol: "005930".to_string(),
            timeframe: "D".to_string(),
            physical_id: None,
            identity_map_revision: None,
        }
    }

    fn file_gen() -> FileGeneration {
        FileGeneration {
            len: 0,
            modified: None,
            #[cfg(unix)]
            device: 0,
            #[cfg(unix)]
            inode: 0,
            #[cfg(unix)]
            ctime_seconds: 0,
            #[cfg(unix)]
            ctime_nanoseconds: 0,
        }
    }

    #[test]
    fn entry_bookkeeping_covers_measured_floor() {
        let cache_key = HistoricalCacheKey {
            physical: key(),
            view: "view-raw".to_string(),
        };
        let dir = std::env::temp_dir().join("bookkeeping-floor-probe");
        let proof = HistoricalStoreProof {
            authority: HistoricalAuthorityProof {
                contract_dir: dir.clone(),
                candle_slot_contract: file_gen(),
                domestic_session_contract: file_gen(),
                us_session_contract: file_gen(),
                candle_slot_fixtures: file_gen(),
                us_identity: None,
            },
            directory: DirectoryGeneration {
                filesystem: file_gen(),
                process_commit: 0,
            },
            file: file_gen(),
        };
        let sha = crate::util::sha256_hex(b"x");
        let measured_floor = std::mem::size_of::<HistoricalCacheEntry>()
            + 2 * std::mem::size_of::<HistoricalCacheKey>()
            + 2 * (cache_key.view.capacity()
                + cache_key.physical.market.capacity()
                + cache_key.physical.symbol.capacity()
                + cache_key.physical.timeframe.capacity())
            + proof.authority.contract_dir.capacity()
            + sha.capacity();
        let got = historical_entry_bookkeeping_bytes(&cache_key, &proof, &sha);
        assert!(got >= measured_floor, "{got} < {measured_floor}");
        assert!(got >= 963, "{got} below audited floor");
    }

    #[test]
    fn checked_manifest_covers_every_asset_class_without_runtime_io() {
        let manifest = seed_manifest().unwrap();
        assert_eq!(manifest.schema_version, 1);
        for asset in [
            AssetClass::IndexKr,
            AssetClass::IndexUs,
            AssetClass::DerivativeKr,
            AssetClass::DerivativeOverseas,
            AssetClass::BondSecurity,
        ] {
            assert!(manifest.seeds.iter().any(|seed| seed.asset == asset));
        }
        // PLAN-v0.3 §3.2: equity 적재는 수집 대상 메뉴가 유일한 입력이다 — 고정 시드 없음.
        assert!(!manifest
            .seeds
            .iter()
            .any(|seed| matches!(seed.asset, AssetClass::EquityKr | AssetClass::EquityUs)));
        // P1: bond-yield seeds were Toss-only and the provider is unavailable.
        assert!(!manifest
            .seeds
            .iter()
            .any(|seed| seed.asset == AssetClass::BondYieldIndicator));
        for seed in &manifest.seeds {
            assert!(!seed.source.trim().is_empty());
            assert!(!seed.timeframes.is_empty());
            assert!(seed.seed_depth_days > 0);
            assert!(!seed.cadence.trim().is_empty());
            if seed.asset == AssetClass::BondSecurity
                || seed.asset == AssetClass::BondYieldIndicator
            {
                assert_eq!(seed.timeframes, ["D"]);
                assert_eq!(seed.unsupported_timeframes, ["1m"]);
            }
        }
    }

    #[test]
    fn bt116_seed_manifest_unifies_kr_and_us_index_minute_timeframes() {
        let manifest = seed_manifest().unwrap();
        let expected_minutes = ["1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];
        let index_seeds: Vec<&SeedEntry> = manifest
            .seeds
            .iter()
            .filter(|seed| matches!(seed.asset, AssetClass::IndexKr | AssetClass::IndexUs))
            .collect();
        assert_eq!(index_seeds.len(), 6);
        let mut minute_seeds = 0;
        for symbol in ["001", "301", "101"] {
            let seed = index_seeds
                .iter()
                .find(|seed| seed.asset == AssetClass::IndexKr && seed.symbol == symbol)
                .expect("index_kr seed");
            let minutes: Vec<&str> = seed
                .timeframes
                .iter()
                .map(String::as_str)
                .filter(|timeframe| timeframe.ends_with('m'))
                .collect();
            assert_eq!(minutes, expected_minutes, "index_kr:{symbol}");
            minute_seeds += minutes.len();
            assert!(seed.unsupported_timeframes.is_empty(), "index_kr:{symbol}");
            // Domestic minute indices are KIS-only; the retired LS history
            // transport can never be selected for this source.
            assert!(seed.source.starts_with("kis:"));
            assert!(!seed.source.contains("ls:"));
            assert!(seed.source.contains("FHKUP03500200"));
        }
        let nasdaq = index_seeds
            .iter()
            .find(|seed| seed.asset == AssetClass::IndexUs && seed.symbol == "NAS@IXIC")
            .expect("index_us NAS@IXIC seed");
        let nasdaq_minutes: Vec<&str> = nasdaq
            .timeframes
            .iter()
            .map(String::as_str)
            .filter(|timeframe| timeframe.ends_with('m'))
            .collect();
        assert_eq!(nasdaq_minutes, expected_minutes, "index_us:NAS@IXIC");
        assert!(nasdaq.unsupported_timeframes.is_empty());
        minute_seeds += nasdaq_minutes.len();
        assert_eq!(minute_seeds, 36);
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            let seed = index_seeds
                .iter()
                .find(|seed| seed.asset == AssetClass::IndexUs && seed.symbol == symbol)
                .expect("index_us seed");
            assert_eq!(seed.timeframes, ["D", "W", "M"], "index_us:{symbol}");
            assert_eq!(seed.unsupported_timeframes, expected_minutes, "index_us:{symbol}");
            assert!(seed.source.starts_with("ls:"));
            assert_eq!(seed.cadence, "daily_at_16_00_et");
        }
    }

    #[test]
    fn missing_store_emits_typed_request_instead_of_fallback() {
        let root_dir = crate::test_temp::TestTempDir::new("historical-reader");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let sink = RecordingSink::default();
        let result = read_required(&root.to_string_lossy(), key(), Some(100), Some(200), &sink);
        assert!(matches!(result, Err(HistoricalReadError::StoreMiss(_))));
        let requests = sink.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].source, RequestSource::ConsumerStoreMiss);
        assert_eq!(requests[0].idempotency_key, "equity_kr:krx:005930:D");
    }

    #[test]
    fn specialized_reader_can_submit_the_identical_typed_miss_contract() {
        let sink = RecordingSink::default();
        let request = submit_store_miss(key(), Some(100), Some(200), &sink).unwrap();
        assert_eq!(request.source, RequestSource::ConsumerStoreMiss);
        assert_eq!(request.required_start_ts, Some(100));
        assert_eq!(request.required_end_ts, Some(200));
        assert_eq!(sink.0.lock().unwrap().as_slice(), [request]);
    }

    #[test]
    fn timeframe_mapping_matches_physical_store_directories() {
        assert_eq!(normalize_timeframe("1d"), "D");
        assert_eq!(normalize_timeframe("1w"), "W");
        assert_eq!(normalize_timeframe("1mo"), "M");
        assert_eq!(normalize_timeframe("1y"), "Y");
        assert_eq!(normalize_timeframe("15M"), "15m");
    }

    #[test]
    fn reader_rejects_invalid_rows_and_never_emits_a_broker_request() {
        let root_dir = crate::test_temp::TestTempDir::new("historical-invalid");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let path = key().store_path(&root.to_string_lossy()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "100,10,9,8,9,1\n").unwrap();
        let sink = RecordingSink::default();
        let result = read_required(&root.to_string_lossy(), key(), None, None, &sink);
        assert!(matches!(
            result,
            Err(HistoricalReadError::InvalidStore { .. })
        ));
        assert!(sink.0.lock().unwrap().is_empty());
        // P8-ZEROVOL-ACCEPT: replay the same 0000Y0 V0/V1 counterexamples.
        let mut zero_key = key();
        zero_key.symbol = "0000Y0".into();
        let zero_path = zero_key.store_path(&root.to_string_lossy()).unwrap();
        let ts = chrono::NaiveDate::from_ymd_opt(2026, 10, 16)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        std::fs::write(&zero_path, format!("{ts},102235,102235,102235,102250,0\n")).unwrap();
        assert_eq!(
            read_required(&root.to_string_lossy(), zero_key.clone(), None, None, &sink).unwrap(),
            vec![Candle::new(ts, 102235.0, 102235.0, 102235.0, 102250.0, 0.0)]
        );
        std::fs::write(&zero_path, format!("{ts},102235,102235,102235,102250,1\n")).unwrap();
        assert!(matches!(
            read_required(&root.to_string_lossy(), zero_key, None, None, &sink),
            Err(HistoricalReadError::InvalidStore { reason, .. }) if reason == "ohlc_outside_range"
        ));
        assert!(sink.0.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reader_requires_full_requested_coverage() {
        let root_dir = crate::test_temp::TestTempDir::new("historical-cover");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let path = key().store_path(&root.to_string_lossy()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "100,9,10,8,9,0\n200,10,11,9,10,1\n").unwrap();
        let sink = RecordingSink::default();
        assert_eq!(
            read_required(&root.to_string_lossy(), key(), Some(100), Some(200), &sink)
                .unwrap()
                .len(),
            2
        );
        assert!(matches!(
            read_required(&root.to_string_lossy(), key(), Some(99), Some(200), &sink),
            Err(HistoricalReadError::StoreMiss(_))
        ));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_index_minute_store_emits_miss_for_calendar_required_end() {
        let root_dir = crate::test_temp::TestTempDir::new("historical-index-minute-stale");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let minute_key = HistoricalKey {
            asset: AssetClass::IndexKr,
            market: "krx".to_string(),
            symbol: "001".to_string(),
            timeframe: "5m".to_string(),
        physical_id: None, identity_map_revision: None,
        };
        let path = minute_key.store_path(&root.to_string_lossy()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let last = chrono::DateTime::parse_from_rfc3339("2026-09-01T15:30:00+09:00")
            .unwrap()
            .timestamp();
        std::fs::write(&path, format!("{last},100,101,99,100,1\n")).unwrap();
        let required = chrono::NaiveDate::from_ymd_opt(2026, 9, 2)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let sink = RecordingSink::default();
        assert!(matches!(
            read_required(
                &root.to_string_lossy(),
                minute_key,
                None,
                Some(required),
                &sink,
            ),
            Err(HistoricalReadError::StoreMiss(_))
        ));
        let requests = sink.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].required_end_ts, Some(required));
        assert_eq!(requests[0].idempotency_key, "index_kr:krx:001:5m");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n7f_history_cache_reuses_only_a_proven_generation_and_covering_range() {
        let root_dir = crate::test_temp::TestTempDir::new("n7f-history-proof");
        let root = root_dir.to_path_buf();
        let data_root = root.to_string_lossy().into_owned();
        let path = key().store_path(&data_root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(&path, "100,9,10,8,9,0\n200,10,11,9,10,1\n").unwrap();

        let cache = HistoricalCandleCache::new();
        let calls = AtomicUsize::new(0);
        let candle = Candle::new(200, 10.0, 11.0, 9.0, 10.0, 1.0);
        let load = || {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![candle])
        };
        let snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
        cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(100),
                Some(200),
                &snapshot,
                load,
            )
            .unwrap();
        cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(150),
                Some(200),
                &snapshot,
                load,
            )
            .unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "covered warm range reuses history"
        );

        cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(150),
                Some(250),
                &snapshot,
                load,
            )
            .unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "advanced end invalidates range proof"
        );

        let replacement = path.with_extension("next");
        std::fs::write(&replacement, "100,9,10,8,9,0\n250,10,11,9,10,1\n").unwrap();
        std::fs::rename(replacement, &path).unwrap();
        let replacement_snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
        cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(150),
                Some(250),
                &replacement_snapshot,
                load,
            )
            .unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "atomic CSV replacement invalidates proof"
        );

        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority-generation-2-is-different",
        )
        .unwrap();
        let changed_snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
        cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(150),
                Some(250),
                &changed_snapshot,
                load,
            )
            .unwrap();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "calendar diagnostics do not invalidate candle values"
        );

        std::fs::write(path.with_extension("csv.recovery-conflict"), "isolated").unwrap();
        let after_marker = cache
            .load_required(
                &data_root,
                key(),
                "J:1d",
                Some(150),
                Some(250),
                &changed_snapshot,
                load,
            )
            .unwrap();
        assert_eq!(after_marker[0], candle);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "a recovery marker cannot hide unchanged valid candles"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f3_in_place_history_change_invalidates_warm_proof() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-f3-in-place");
        let root = root_dir.to_path_buf();
        let data_root = root.to_string_lossy().into_owned();
        let path = key().store_path(&data_root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(&path, "100,9,10,8,9,0\n").unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let cache = HistoricalCandleCache::new();
        let calls = AtomicUsize::new(0);
        for expected in [1, 2] {
            let snapshot =
                HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
            cache
                .load_required(
                    &data_root,
                    key(),
                    "J:1d",
                    Some(100),
                    Some(100),
                    &snapshot,
                    || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok(vec![Candle::new(100, 9.0, 10.0, 8.0, expected as f64, 0.0)])
                    },
                )
                .unwrap();
            if expected == 1 {
                std::fs::write(&path, "100,8,10,7,9,0\n").unwrap();
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f3_warm_io_counters_and_in_place_revalidation() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-f3-warm-io");
        let root = root_dir.to_path_buf();
        let data_root = root.to_string_lossy().into_owned();
        let path = key().store_path(&data_root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let first = "100,9,10,8,9,0\n";
        std::fs::write(&path, first).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let cache = HistoricalCandleCache::new();
        let sink = RecordingSink::default();
        let load = || {
            read_required(&data_root, key(), Some(100), Some(100), &sink)
                .map_err(|error| error.to_string())
        };
        let measure = || {
            PROOF_IO_COUNTERS.with(|counters| counters.set(Some((0, 0))));
            let snapshot =
                HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
            let close = cache
                .load_required(
                    &data_root,
                    key(),
                    "J:1d",
                    Some(100),
                    Some(100),
                    &snapshot,
                    load,
                )
                .unwrap()[0]
                .close;
            let counters = PROOF_IO_COUNTERS.with(|counters| counters.replace(None).unwrap());
            (close, counters)
        };
        let cold = measure();
        let warm = measure();
        std::fs::write(&path, "100,8,10,7,8,0\n").unwrap();
        let changed = measure();
        let warm_again = measure();
        println!("cold={cold:?} warm={warm:?} changed={changed:?} warm_again={warm_again:?}");
        assert_eq!(cold, (9.0, ((first.len() * 2) as u64, 1)));
        assert_eq!(warm, (9.0, (0, 0)));
        assert_eq!(changed, (8.0, ((first.len() * 2) as u64, 1)));
        assert_eq!(warm_again, (8.0, (0, 0)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f2_f1_f3_cutover_generation_invalidates_proof_bearing_cache() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-f2-f1-f3-cutover");
        let root = root_dir.to_path_buf();
        let data_root = root.to_string_lossy().into_owned();
        let path = key().store_path(&data_root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(&path, "100,9,10,8,9,0\n").unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let cache = HistoricalCandleCache::new();
        let calls = AtomicUsize::new(0);
        for cutover in [None, Some("schema-3-generation")] {
            if let Some(cutover) = cutover {
                std::fs::write(
                    root.join("shared/market-calendar/nxt-cutover.json"),
                    cutover,
                )
                .unwrap();
            }
            let snapshot =
                HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
            cache
                .load_required(
                    &data_root,
                    key(),
                    "J:1d",
                    Some(100),
                    Some(100),
                    &snapshot,
                    || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok(vec![Candle::new(100, 9.0, 10.0, 8.0, 9.0, 0.0)])
                    },
                )
                .unwrap();
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "calendar cutover diagnostics do not change stored candle values"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f4_cache_policy_and_measurement_use_adopted_bytes() {
        assert_eq!(
            crate::candle_cache_budget::CACHE_BUDGET_HIGH_BYTES,
            268_435_456
        );
        assert_eq!(
            crate::candle_cache_budget::CACHE_BUDGET_LOW_BYTES,
            214_748_364
        );
        assert_eq!(
            crate::candle_cache_budget::CACHE_ENTRY_MAX_BYTES,
            67_108_864
        );
        let budget = crate::candle_cache_budget::SharedCandleBudget::new();
        let cache = HistoricalCandleCache::with_budget(budget.clone());
        let legacy = crate::candle::CandleStore::with_budget(budget);
        assert_eq!(
            cache.metrics(),
            HistoricalCacheMetrics {
                retained_bytes: 0,
                pinned_evicted_bytes: 0,
                entries: 0,
                evictions: 0,
                rejections: 0,
            }
        );
        legacy
            .put(
                "J::005930::1d",
                vec![Candle::new(100, 9.0, 10.0, 8.0, 9.0, 1.0)],
            )
            .unwrap();
        assert!(
            cache.metrics().retained_bytes > 0,
            "legacy cache charge must be visible through the historical shared budget"
        );
    }

    #[test]
    fn n13_f4_eviction_reclaims_legacy_and_historical_indexes() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-f4-index-reclaim");
        let root = root_dir.to_path_buf();
        let data_root = root.to_string_lossy().into_owned();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();

        let historical_keys = (0..6)
            .map(|index| HistoricalKey {
                asset: AssetClass::EquityKr,
                market: "krx".to_string(),
                symbol: format!("H{index:05}"),
                timeframe: "D".to_string(),
            physical_id: None, identity_map_revision: None,
            })
            .collect::<Vec<_>>();
        for key in &historical_keys {
            let path = key.store_path(&data_root).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let rows = (1..=20)
                .map(|ts| format!("{ts},9,10,8,9,1\n"))
                .collect::<String>();
            std::fs::write(path, rows).unwrap();
        }

        let budget = crate::candle_cache_budget::SharedCandleBudget::with_limits(4096, 2048, 4096);
        let historical = HistoricalCandleCache::with_budget(budget.clone());
        let legacy = crate::candle::CandleStore::with_budget(budget.clone());
        let snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root).unwrap());
        let sink = RecordingSink::default();

        for (index, key) in historical_keys.into_iter().enumerate() {
            legacy
                .put(
                    &format!("legacy::{index:05}"),
                    (1..=20)
                        .map(|ts| Candle::new(ts, 9.0, 10.0, 8.0, 9.0, 1.0))
                        .collect(),
                )
                .unwrap();
            let loader_key = key.clone();
            historical
                .load_required(
                    &data_root,
                    key,
                    "J:1d",
                    Some(1),
                    Some(20),
                    &snapshot,
                    || {
                        read_required(&data_root, loader_key, Some(1), Some(20), &sink)
                            .map_err(|error| error.to_string())
                    },
                )
                .unwrap();
        }

        let metrics = budget.metrics();
        let legacy_indexes = legacy.index_entries();
        let historical_indexes = historical.index_entries();
        assert!(metrics.evictions > 0, "working set must force eviction");
        assert!(
            metrics.charged_bytes <= 4096,
            "reported charge stays bounded"
        );
        assert_eq!(
            legacy_indexes + historical_indexes,
            metrics.resident_entries,
            "eviction must reclaim both cache indexes without an observation call"
        );
        assert!(legacy_indexes < 6, "legacy stale indexes must be reclaimed");
        assert!(
            historical_indexes < 6,
            "historical stale indexes must be reclaimed"
        );

        std::fs::remove_dir_all(root).unwrap();
    }

#[test]
    fn missing_required_end_submits_backfill() {
        use crate::historical_reader::{AssetClass, BackfillRequest, BackfillSink, HistoricalKey};
        struct Sink(std::sync::Mutex<Vec<BackfillRequest>>);
        impl BackfillSink for Sink {
            fn submit(&self, request: BackfillRequest) -> Result<(), String> {
                self.0.lock().unwrap().push(request);
                Ok(())
            }
        }
        let root_dir = crate::test_temp::TestTempDir::new("n7f-stale");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(root.join("candle-store/krx/1m")).unwrap();
        std::fs::write(
            root.join("candle-store/krx/1m/005930.csv"),
            "1788483600,90,90,90,90,10\n",
        )
        .unwrap();
        let sink = Sink(Default::default());
        let read = crate::historical_reader::read_required(
            root.to_str().unwrap(),
            HistoricalKey {
                asset: AssetClass::EquityKr,
                market: "krx".into(),
                symbol: "005930".into(),
                timeframe: "1m".into(),
            physical_id: None, identity_map_revision: None,
            },
            None,
            Some(1788483660),
            &sink,
        );
        assert!(read.is_err());
        assert_eq!(sink.0.lock().unwrap()[0].required_end_ts, Some(1788483660));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt151_http_recovery_pending_timeout_maps_to_transient_busy() {
        use std::time::{Duration, Instant};
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let path = key().store_path(&root).unwrap();
        let c = crate::candle_wal::coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        let guard = owner.begin_active_commit(&c);
        let snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&root).unwrap());
        let cache = HistoricalCandleCache::new();
        let started = Instant::now();
        let result = with_retry_limits(
            Duration::from_millis(500),
            Duration::from_millis(120),
            || {
                cache.load_required_http(&root, key(), "bt151-http", None, None, &snapshot, || {
                    Ok(vec![])
                })
            },
        );
        let elapsed = started.elapsed();
        drop(guard);
        owner.set_projection_pending(&c, None);
        match result {
            Err(HistoricalCacheLoadError::TransientBusy(reason)) => {
                assert!(reason.contains("recovery_pending"), "{reason}");
            }
            other => panic!("expected TransientBusy after HTTP recovery timeout, got {other:?}"),
        }
        assert!(
            elapsed >= Duration::from_millis(100) && elapsed < Duration::from_millis(800),
            "HTTP recovery timeout did not honor the injected limit: {elapsed:?}"
        );
    }

    #[test]
    fn bt151_http_recovery_precheck_and_loader_share_one_retry_deadline() {
        use std::time::{Duration, Instant};
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let path = key().store_path(&root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "100,9,10,8,9,1\n").unwrap();
        let c = crate::candle_wal::coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        let guard = owner.begin_active_commit(&c);
        let release_owner = owner.clone();
        let release_coordinate = c.clone();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            release_owner.set_projection_pending(&release_coordinate, None);
            drop(guard);
        });
        let snapshot =
            HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&root).unwrap());
        let cache = HistoricalCandleCache::new();
        let sink = RecordingSink::default();
        let _parser = owner.parse.lock().unwrap();
        let started = Instant::now();
        let result = with_retry_limits(
            Duration::from_millis(1000),
            Duration::from_millis(300),
            || {
                cache.load_required_http(&root, key(), "bt151-shared", None, None, &snapshot, || {
                    crate::historical_reader::read_required_http(
                        &root,
                        key(),
                        None,
                        None,
                        &sink,
                    )
                    .map_err(|error| error.to_string())
                })
            },
        );
        let elapsed = started.elapsed();
        releaser.join().unwrap();
        assert!(result.is_err(), "held parser must keep the loader transient: {result:?}");
        assert!(
            elapsed >= Duration::from_millis(250),
            "loader must use the remaining shared budget: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(370),
            "precheck and loader must share one 300ms deadline, not two: {elapsed:?}"
        );
    }
}

#[cfg(test)]
mod uncover_d2_optional_tests {
    use super::*;
    #[test]
    fn uncover_d2_optional_reader_keeps_damage_distinct_from_absence() {
        let root_dir = crate::test_temp::TestTempDir::new("uncover-d2");
        let root = root_dir.to_path_buf();
        let key=HistoricalKey{asset:AssetClass::EquityUs,market:"us".into(),symbol:"AAPL".into(),timeframe:"D".into(),
        physical_id: None, identity_map_revision: None,
        };
        let path=key.store_path(root.to_str().unwrap()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(read_optional(root.to_str().unwrap(),key.clone(),false).unwrap(),None);
        std::fs::write(&path,"").unwrap();
        assert_eq!(read_optional(root.to_str().unwrap(),key.clone(),false).unwrap(),None);
        let body="86400,10,12,9,11,7\n";
        std::fs::write(&path,body).unwrap();
        assert_eq!(read_optional(root.to_str().unwrap(),key.clone(),false).unwrap().unwrap(),vec![Candle::new(86400,10.,12.,9.,11.,7.)]);
        std::fs::write(&path,"broken,row\n").unwrap();
        assert!(matches!(read_optional(root.to_str().unwrap(),key.clone(),false),Err(HistoricalReadError::InvalidStore{..})));
        assert_eq!(std::fs::read_to_string(&path).unwrap(),"broken,row\n");
        std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
        assert!(matches!(read_optional(root.to_str().unwrap(),key,false),Err(HistoricalReadError::InvalidStore{..})));
        std::fs::remove_dir_all(root).unwrap();
    }
}
