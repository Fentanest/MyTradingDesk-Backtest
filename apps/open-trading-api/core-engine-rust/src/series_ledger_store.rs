//! M2 physical-v2 series ledger. Logical DTOs and the existing store-ref resolver
//! remain authoritative. Readers pin immutable metadata; hot writers replace one
//! coordinate and publish metadata only for a new coordinate. Offline migration
//! uses a private candidate and never makes it readable before explicit activate.
//! The global input cap remains 1 GiB; import/resume/verify/activate may exceed it
//! only when the cap exactly binds one frozen source's byte length and SHA-256.
//! OS owner -> generation lease -> caller CSV lock -> projection -> metadata
//! publication is the fixed lock order. A receipt binds evidence; it never grants
//! permission to skip the canonical CSV/proof checks.

#[path = "series_ledger_store/cleanup.rs"]
pub mod cleanup;
#[path = "series_ledger_store/format.rs"]
pub mod format;
#[path = "series_ledger_store/logical_tool.rs"]
pub mod logical_tool;
#[path = "series_ledger_store/migration.rs"]
pub mod migration;
#[path = "series_ledger_store/owner.rs"]
pub mod owner;
#[path = "series_ledger_store/paths.rs"]
pub mod paths;
#[path = "series_ledger_store/reader.rs"]
pub mod reader;
#[path = "series_ledger_store/audit_release.rs"]
pub(crate) mod audit_release;
#[path = "series_ledger_store/tool.rs"]
pub mod tool;
#[path = "series_ledger_store/writer.rs"]
pub mod writer;

#[cfg(test)]
pub use owner::ToolExclusivePurpose;
pub use owner::{
    ExclusiveLease, ExclusivePurpose, LegacyWritePermit, NewWritePermit, RuntimeWritePermit,
    StoreHandle,
};
#[cfg(test)]
use reader::ReceiptBinding;
pub use reader::{ProjectionCheck, ReadView, StoreSelection, WalProjection};
use std::{fmt, io};

/// Main keeps this owner alive; callers never acquire an OS owner implicitly.
pub fn open_owner(root: &std::path::Path) -> Result<std::sync::Arc<StoreHandle>> {
    StoreHandle::open_owner(
        root,
        &Caps::default(),
        std::sync::Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )
}

pub fn legacy_write(root: &str) -> Result<LegacyWritePermit> {
    StoreHandle::for_registered_root(std::path::Path::new(root))?.try_legacy_write()
}

/// Create the empty physical-v2 store for a genuinely new installation. Returns
/// `Ok(false)` for any existing legacy/new store so recovery paths stay intact.
pub(crate) fn initialize_empty_new_store(
    data_root: &std::path::Path,
    now: chrono::DateTime<chrono::Utc>,
    limits: crate::data_integrity_ledger::ReconcileLimits,
) -> Result<bool> {
    writer::initialize_empty_new_store(data_root, now, limits)
}

/// Production admission follows the durable store selection. The returned
/// shared generation permit must be acquired before the caller's CSV lock.
pub fn runtime_write(root: &str) -> Result<RuntimeWritePermit> {
    StoreHandle::for_registered_root(std::path::Path::new(root))?.try_runtime_write()
}

static CONTENTION_JITTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Shared CLI/store input-format error constructor.
pub(crate) fn invalid(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::InvalidFormat, detail)
}

/// Parse a positive `usize` CLI flag value.
pub(crate) fn parse_usize(
    values: &std::collections::BTreeMap<String, String>,
    key: &str,
) -> Result<usize> {
    values
        .get(key)
        .ok_or_else(|| invalid(format!("missing --{key}")))?
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid(format!("invalid --{key}")))
}

/// Shared logical series identity resolver used by CLI/owner entry points.
pub(crate) fn resolver() -> owner::IdentityResolver {
    std::sync::Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref)
}

/// Retry only generation contention before any coordinate or provider work.
/// Bounded staggered async retries break thundering-herd lockstep across
/// concurrent US/KR writers and bad-row summary readers.
pub async fn runtime_write_after_contention(root: &str) -> Result<RuntimeWritePermit> {
    for base_ms in [15u64, 30, 60, 120, 200, 300] {
        match runtime_write(root) {
            Err(error) if error.kind == ErrorKind::GenerationBusy => {
                let jitter =
                    CONTENTION_JITTER.fetch_add(7, std::sync::atomic::Ordering::Relaxed) % 17;
                tokio::time::sleep(std::time::Duration::from_millis(base_ms + jitter)).await;
            }
            result => return result,
        }
    }
    runtime_write(root)
}

#[cfg(test)]
pub(crate) fn test_owner(root: impl AsRef<std::path::Path>) -> std::sync::Arc<StoreHandle> {
    let root = root.as_ref();
    assert!(
        root.starts_with(std::env::temp_dir()),
        "synthetic root only"
    );
    std::fs::create_dir_all(root).unwrap();
    // Synthetic WAL writers need dated proofs, including historical fixture
    // dates. Missing-calendar rejection tests construct their root explicitly.
    let calendar = root.join("shared/market-calendar/market-ledger.json");
    let old_empty_fixture =
        br#"{"schema_version":2,"writer_revision":"","generated_at":"","entries":[]}"#;
    if !calendar.exists() || std::fs::read(&calendar).is_ok_and(|bytes| bytes == old_empty_fixture)
    {
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        let dates = (1..=31)
            .map(|day| format!("197001{day:02}"))
            .chain((1..=31).map(|day| format!("199408{day:02}")))
            .chain((1..=365).map(|ordinal| {
                chrono::NaiveDate::from_yo_opt(2026, ordinal)
                    .unwrap()
                    .format("%Y%m%d")
                    .to_string()
            }));
        let entries = dates
            .flat_map(|date| {
                [("kr", "krx"), ("us", "regular")]
                    .into_iter()
                    .map(move |(market, venue)| {
                        serde_json::json!({
                            "market":market,"venue":venue,"date":date,
                            "state":"confirmed_open","source":"test-fixture",
                            "proof":{
                                "proof_id":format!("test-owner:{market}:{venue}:{date}"),
                                "kind":"test-fixture","provider_record_refs":[],
                                "raw_response_refs":[],"request_hashes":[],
                                "response_hashes":[],"end_proofs":[],
                                "source_refs":[],"source_row_hashes":[]
                            }
                        })
                    })
            })
            .collect::<Vec<_>>();
        std::fs::write(
            calendar,
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2,"writer_revision":"","generated_at":"","entries":entries
            }))
            .unwrap(),
        )
        .unwrap();
    }
    open_owner(root).unwrap()
}

/// Separate from EngineState so synthetic state literals do not acquire disk
/// ownership. Axum's Extension keeps the owner strongly alive through shutdown.
pub struct Startup {
    pub owner: Option<std::sync::Arc<StoreHandle>>,
    pub error: Option<String>,
}
fn failure_scope(reason: &str) -> &'static str {
    if reason.contains("recovery_scope_unresolved:") {
        "scope_unresolved"
    } else {
        "global_trust"
    }
}

impl Startup {
    pub fn acquire(root: &str) -> Self {
        let result = paths::Dir::create_root(std::path::Path::new(root))
            .and_then(|_root| open_owner(std::path::Path::new(root)));
        match result {
            Ok(owner) => Self {
                owner: Some(owner),
                error: None,
            },
            Err(error) => Self {
                owner: None,
                error: Some(error.to_string()),
            },
        }
    }
    pub fn readiness(&self) -> serde_json::Value {
        let mut status = self
            .owner
            .as_ref()
            .map(|owner| owner.recovery_status())
            .unwrap_or_else(|| serde_json::json!({"pending_count":0,"pending_reasons":{}}));
        if let Some(error) = self.error.as_ref() {
            if let Some(owner) = self.owner.as_ref() {
                owner.clear_readiness();
            }
            status["ready"] = serde_json::json!(false);
            status["failure_scope"] = serde_json::json!(failure_scope(error));
            status["reason"] = serde_json::json!(error);
            return status;
        }
        let Some(owner) = self.owner.as_ref() else {
            status["ready"] = serde_json::json!(false);
            status["failure_scope"] = serde_json::json!("global_trust");
            status["reason"] = serde_json::json!("owner unavailable");
            return status;
        };
        if let Err(error) = owner.check_startup_write().and_then(|_| owner.assert_owner()) {
            owner.clear_readiness();
            let reason = error.to_string();
            status["ready"] = serde_json::json!(false);
            status["failure_scope"] = serde_json::json!(failure_scope(&reason));
            status["reason"] = serde_json::json!(reason);
            return status;
        }
        let selection = match owner.try_read_view() {
            Ok(view) => {
                let selection = view.selection();
                owner.record_readiness(selection, view.root());
                selection
            }
            Err(error) => {
                // One cache read only: a file change between two calls must not
                // turn a revalidated snapshot into a panic on the health path.
                let snapshot = if error.kind == ErrorKind::GenerationBusy {
                    owner.cached_readiness()
                } else {
                    None
                };
                match snapshot {
                    Some(snapshot) => {
                        status["readiness_source"] = serde_json::json!("snapshot");
                        snapshot.selection
                    }
                    None => {
                        owner.clear_readiness();
                        status["ready"] = serde_json::json!(false);
                        let reason = error.to_string();
                        status["failure_scope"] = serde_json::json!(failure_scope(&reason));
                        status["reason"] = serde_json::json!(reason);
                        return status;
                    }
                }
            }
        };
        status["ready"] = serde_json::json!(true);
        status["selection"] = serde_json::json!(format!("{selection:?}"));
        status["write"] = serde_json::json!(if selection == StoreSelection::New {
            "new"
        } else {
            "old"
        });
        status
    }

}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    OwnerBusy,
    GenerationBusy,
    NewActiveReadOnly,
    NoStoreWithCandidate,
    UnknownActivation,
    InvalidFormat,
    InvalidPath,
    IdentityMismatch,
    StorageUnavailable,
    CapacityExceeded,
    OwnerMismatch,
}

#[derive(Debug)]
pub struct StoreError {
    pub kind: ErrorKind,
    pub detail: String,
    pub io: Option<io::Error>,
    /// Ledger-owned date evidence; diagnostic text alone cannot authorize isolation.
    pub missing_calendar_date: Option<chrono::NaiveDate>,
}
impl StoreError {
    pub fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
            io: None,
            missing_calendar_date: None,
        }
    }
    pub fn storage(detail: impl Into<String>, io: io::Error) -> Self {
        Self {
            kind: ErrorKind::StorageUnavailable,
            detail: detail.into(),
            io: Some(io),
            missing_calendar_date: None,
        }
    }
    pub fn is_not_found(&self) -> bool {
        self.io
            .as_ref()
            .is_some_and(|e| e.kind() == io::ErrorKind::NotFound)
    }
}
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)?;
        if let Some(e) = &self.io {
            write!(f, ": {e}")?;
        }
        Ok(())
    }
}
impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.io.as_ref().map(|e| e as _)
    }
}
pub type Result<T> = std::result::Result<T, StoreError>;

/// The adopted 32-value execution manifest. Counts and latency/RSS targets are
/// kept beside byte caps so the tool and gate serialize one exact contract.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Caps {
    pub os_writer_processes: usize,
    pub hot_projection_concurrency: usize,
    pub comparison_concurrency: usize,
    pub max_input_bytes: usize,
    pub max_series: usize,
    #[allow(dead_code)] // Full logical import budget; no production tool yet.
    pub max_date_entries: usize,
    pub max_coordinate_bytes: usize,
    pub max_coordinate_dates: usize,
    pub max_metadata_page_bytes: usize,
    pub max_metadata_root_bytes: usize,
    pub max_metadata_lock_pin_cache_bytes: usize,
    pub max_hot_transient_bytes: usize,
    pub max_harness_rss_one_writer_bytes: usize,
    pub max_harness_rss_two_hot_projection_bytes: usize,
    pub warm_samples: usize,
    pub normal_hot_p95_ms: u64,
    pub largest_hot_p95_ms: u64,
    pub lease_wait_p95_ms: u64,
    pub metadata_publication_lock_p95_ms: u64,
    pub max_hot_coordinate_temporaries: usize,
    pub max_metadata_publication_sets: usize,
    pub max_scratch_bytes: u64,
    pub max_new_files_and_directories: usize,
    pub cargo_build_jobs: usize,
    pub small_fault_case_deadline_seconds: u64,
    pub small_matrix_deadline_seconds: u64,
    pub import_deadline_seconds: u64,
    pub unrelated_coordinate_payload_reads: usize,
    pub unrelated_coordinate_payload_writes: usize,
    pub date_only_full_index_rewrites: usize,
    pub hot_whole_ledger_parse_sort: usize,
}
impl Default for Caps {
    fn default() -> Self {
        Self {
            os_writer_processes: 1,
            hot_projection_concurrency: 4,
            comparison_concurrency: 1,
            // 2026-09-23 re-judged from the operational M2 run (862 MB ledger):
            // 2x headroom for source-bound import. The reverse export to the
            // legacy file was retired 2026-12-02 (B#24); recovery uses the
            // pre-reflect data copy (data/bt-reflect-rollback-*) only.
            max_input_bytes: 2_147_483_648,
            max_series: 100_000,
            max_date_entries: 4_000_000,
            max_coordinate_bytes: 8_388_608,
            max_coordinate_dates: 16_384,
            max_metadata_page_bytes: 1_048_576,
            max_metadata_root_bytes: 131_072,
            max_metadata_lock_pin_cache_bytes: 67_108_864,
            max_hot_transient_bytes: 134_217_728,
            max_harness_rss_one_writer_bytes: 536_870_912,
            max_harness_rss_two_hot_projection_bytes: 805_306_368,
            warm_samples: 100,
            normal_hot_p95_ms: 250,
            largest_hot_p95_ms: 2_000,
            lease_wait_p95_ms: 50,
            metadata_publication_lock_p95_ms: 250,
            max_hot_coordinate_temporaries: 2,
            max_metadata_publication_sets: 1,
            max_scratch_bytes: 4_294_967_296,
            max_new_files_and_directories: 250_000,
            cargo_build_jobs: 2,
            small_fault_case_deadline_seconds: 30,
            small_matrix_deadline_seconds: 600,
            import_deadline_seconds: 600,
            unrelated_coordinate_payload_reads: 0,
            unrelated_coordinate_payload_writes: 0,
            date_only_full_index_rewrites: 0,
            hot_whole_ledger_parse_sort: 0,
        }
    }
}

#[cfg(test)]
#[path = "series_ledger_store/tests.rs"]
mod tests;

#[cfg(test)]
pub(crate) use tests::{
    test_empty_physical_store, test_materialize_physical, test_recover_physical_store,
};

/// Add dated synthetic evidence through the existing fixture owner.
#[cfg(test)]
pub(crate) fn test_add_calendar_dates(root: &std::path::Path, dates: &[&str]) {
    assert!(root.starts_with(std::env::temp_dir()));
    let path = root.join("shared/market-calendar/market-ledger.json");
    let mut ledger: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let entries = ledger["entries"].as_array_mut().unwrap();
    let template = entries
        .iter()
        .find(|e| e["market"] == "us")
        .unwrap()
        .clone();
    for date in dates {
        let mut entry = template.clone();
        entry["date"] = (*date).into();
        entry["proof"]["proof_id"] = format!("test-owner:us:regular:{date}").into();
        entries.push(entry);
    }
    crate::backfill_util::write_atomic(&path, &ledger.to_string()).unwrap();
}
