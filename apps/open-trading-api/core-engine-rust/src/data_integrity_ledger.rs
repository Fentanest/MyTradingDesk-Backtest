//! M2: bootstrap rechecks under exclusive admission; WAL apply borrows its permit.
//! Full reconciliation streams each completed series into a guarded replacement
//! and returns only its summary, so the legacy bootstrap path never retains the
//! complete logical ledger beside its CSV scan state.
//! Exclusive reconciliation must not recursively acquire a shared generation lease.
//! N1 D-1 double-prime: dual readers precede v2 writers. Sparse exceptions
//! bind the N2 contract and raw sources; unknown NXT dates never project KRX.
//! N7-D serializes WAL projections with reconciliation in this same N1 schema.
//! Legacy rows remain partial and require direct evidence plus applied WAL; a
//! separate recovery coverage ledger was rejected as a second authority.
//! N7-D: Readers accept legacy six-column and v2 ten-column rows before writer
//! rollout; dropping v2 rows would silently turn valid history into store misses.
//! N1 canonical market-calendar and series-date ledgers.
//!
//! The API gateway owns provider transport and writes immutable calendar
//! response caches; this module is the sole writer of their canonical
//! `(market, venue, date)` projection. Historical open seeds require the exact
//! LS index intersections fixed by the N1 plan. Absence from an index series is
//! never converted to a closure. A schema-valid, completed LS exact-date
//! zero-row response can close a US date; legacy KIS positive rows still prove open.
//!
//! The separate series-date ledger reconciles only the latest 31 calendar days
//! when no checkpoint exists, after the listener opens. An existing checkpoint
//! is advanced by WAL projection; rescanning all series on every restart was
//! rejected for the P0 O(WAL) recovery contract. `expected` is derived from a confirmed-open calendar date
//! and bounded listing/eligibility evidence; closed dates are not multiplied by
//! every symbol. A verified zero-volume equity daily row on either market may prove a missing minute
//! series as `no_trade`, while an unexplained open-date absence remains `retry`.
//! Store rows alone do not prove an intraday provider walk ended, so legacy
//! minute rows remain `partial` unless a retained provider proof covers them.
//!
//! File, byte, entry, and wall-clock caps are hard failure boundaries. A capped
//! or malformed reconciliation writes a durable failure record and retains the
//! last good ledger; publishing a partial snapshot or silently treating skipped
//! files as complete was rejected. Neither reconciliation path owns a broker
//! client, so startup recovery cannot itself emit provider traffic.
//!
//! N14-A adds replay-validated explicit US holiday observations.  Early-close
//! clocks are archival metadata and never boundary overrides.  Conflicting
//! confirmed facts collapse to the existing Unverified wire state and remain
//! immune to lower-grade rule projection.  A new enum, list absence as open,
//! and publication by a writer that cannot preserve the metadata were rejected.
//! N14-A repair accumulates independent proofs before one final decision; readers
//! replay only ledger-bound evidence after invalidation. I/O failures propagate
//! separately from malformed snapshots, which retain last-good evidence.

#[cfg(test)]
pub(crate) mod cal0_weekday_tests;
#[cfg(test)]
pub(crate) mod cal0_weekend_tests;
#[cfg(test)]
mod cal0f_tests;
pub(crate) mod calendar_resolver;
pub(crate) mod domestic_periods;
mod kr_provider;
pub(crate) mod live_snapshot;
#[cfg(test)]
mod n14_a_repairs;
pub(crate) mod replay_cache;
pub(crate) mod weekend_rules;
#[cfg(test)]
use calendar_resolver::resolve_calendar_evidence;
use calendar_resolver::{replay_holiday_entry, CalendarAccumulator};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Utc};
use chrono_tz::{America::Chicago, America::New_York, Asia::Seoul, Tz, UTC};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::candle_ingestion::{IngestionRequest, RequestState};
use crate::state::EngineState;

static SERIES_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

use crate::calendar_contract::{
    self, BoundaryOverrides, Contract, MARKET_LEDGER_READ_VERSIONS, MARKET_LEDGER_WRITE_VERSION,
    PROVIDER_CACHE_READ_VERSIONS,
};
pub(crate) const SERIES_LEDGER_SCHEMA: u32 = 1;
const RECENT_CALENDAR_DAYS: i64 = 30;
pub const HOLIDAY_WRITER_REVISION: &str = "n14-holiday-observation-writer-v1";
const HOLIDAY_PROOF_DOMAIN: &str = "n14-holiday-observation-v1";
const FINNHUB_HOLIDAY_PROVIDER: &str = "finnhub-us-holiday";
const FINNHUB_HOLIDAY_SOURCE: &str = "finnhub:market-holiday";
// Explicit absence markers are opaque evidence-list strings, never confirmed
// market proofs. Consumers reject the existing `unavailable:` namespace.
#[cfg(test)]
pub(crate) const CALENDAR_BEFORE_COVERAGE: &str = "unavailable:before_market_calendar_coverage";
#[cfg(test)]
pub(crate) const US_MINUTE_WEEKEND_CALENDAR_UNAVAILABLE: &str =
    "unavailable:us_minute_weekend_outside_weekday_calendar";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CalendarState {
    ConfirmedOpen,
    ConfirmedClosed,
    RuleProjectedOpen,
    RuleProjectedClosed,
    Unverified,
}

impl CalendarState {
    pub fn is_confirmed(self) -> bool {
        matches!(self, Self::ConfirmedOpen | Self::ConfirmedClosed)
    }
    pub fn is_open(self) -> bool {
        matches!(self, Self::ConfirmedOpen | Self::RuleProjectedOpen)
    }
    pub fn basis(self) -> &'static str {
        match self {
            Self::ConfirmedOpen | Self::ConfirmedClosed => "confirmed",
            Self::RuleProjectedOpen | Self::RuleProjectedClosed => "rule_projected",
            Self::Unverified => "unverified",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CalendarProof {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official: Option<crate::official_calendar::OfficialEvidence>,
    pub proof_id: String,
    pub kind: String,
    pub provider_record_refs: Vec<String>,
    pub raw_response_refs: Vec<String>,
    pub request_hashes: Vec<String>,
    pub response_hashes: Vec<String>,
    pub end_proofs: Vec<String>,
    pub source_refs: Vec<String>,
    pub source_row_hashes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HolidayCoverage {
    pub coverage_kind: String,
    pub observed_years: Vec<i32>,
    pub coverage_years: Vec<i32>,
    pub observed_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HolidayObservationProof {
    pub proof_id: String,
    pub raw_response_ref: String,
    pub raw_response_hash: String,
    pub semantic_request_hash: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HolidayObservation {
    pub kind: String,
    pub regular_close_local: Option<String>,
    pub timezone: String,
    pub after_close_local: Option<String>,
    pub source: String,
    pub proof: HolidayObservationProof,
    pub coverage: HolidayCoverage,
}

// Field order is the cross-language canonical JSON contract shared with Go.
#[derive(Serialize)]
struct HolidayObservationProofMaterial<'a> {
    domain: &'a str,
    market: &'a str,
    venue: &'a str,
    date: &'a str,
    kind: &'a str,
    regular_close_local: &'a Option<String>,
    timezone: &'a str,
    after_close_local: &'a Option<String>,
    source: &'a str,
    raw_response_ref: &'a str,
    raw_response_hash: &'a str,
    semantic_request_hash: &'a str,
    coverage: &'a HolidayCoverage,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct MarketCalendarEntry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub basis: String,
    pub market: String,
    pub venue: String,
    pub date: String,
    pub state: CalendarState,
    pub source: String,
    pub proof: CalendarProof,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_overrides: Option<BoundaryOverrides>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holiday_observation: Option<HolidayObservation>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct MarketCalendarLedger {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub writer_revision: String,
    pub generated_at: String,
    pub entries: Vec<MarketCalendarEntry>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct ProviderCalendarRecord {
    schema_version: u32,
    provider: String,
    market: String,
    venue: String,
    date: String,
    endpoint: String,
    tr: String,
    tr_cont: String,
    http_status: u16,
    provider_code: String,
    request: BTreeMap<String, String>,
    request_hash: String,
    attempted_at: String,
    response_hash: String,
    raw_response_ref: String,
    schema_ok: bool,
    completed: bool,
    end_proof: String,
    exact_positive_rows: usize,
    rows_total: usize,
    days: Vec<ProviderCalendarDay>,
    error_class: String,
    boundary_overrides: Option<BoundaryOverrides>,
    holiday_observations: BTreeMap<String, HolidayObservation>,
    coverage: Option<HolidayCoverage>,
    /// Retained attempt identifier; legacy records may leave it empty.
    /// LS closure no longer requires a matching KIS round.
    #[serde(skip_serializing_if = "String::is_empty")]
    requery_round: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FinnhubHolidayRow {
    event_name: String,
    at_date: String,
    trading_hour: String,
    #[allow(dead_code)]
    post_market: String,
}

#[derive(Clone, Debug, Deserialize)]
struct FinnhubHolidayEnvelope {
    exchange: String,
    timezone: String,
    data: Vec<FinnhubHolidayRow>,
}

#[derive(Clone, Debug, Deserialize)]
struct CalendarProviderStatus {
    schema_version: u32,
    provider: String,
    attempted_at: String,
    status: String,
    #[allow(dead_code)]
    reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct MarketCalendarQueryResponse {
    pub state: CalendarState,
    pub basis: String,
    pub reason: String,
    pub proof: Option<CalendarProof>,
    pub observed_at: Option<String>,
    pub coverage: Option<HolidayCoverage>,
    pub refresh_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holiday_observation: Option<HolidayObservation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_schedule: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct ProviderCalendarDay {
    date: String,
    opnd_yn: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SeriesDateState {
    Complete,
    NoTrade,
    Partial,
    Retry,
    Terminal,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct EligibilityEvidence {
    pub listing_start_date: Option<String>,
    pub listing_start_proof: String,
    pub listing_end_date: Option<String>,
    pub listing_end_proof: String,
    pub eligibility_start_date: String,
    pub eligibility_start_proof: String,
    pub eligibility_end_date: Option<String>,
    pub eligibility_end_proof: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeriesDateEntry {
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub provider_bad_rows:Vec<String>,
    pub trading_date: String,
    pub state: SeriesDateState,
    pub expected: bool,
    pub attempt_count: u32,
    pub next_retry_at: Option<String>,
    pub last_error_class: Option<String>,
    pub proof_id: String,
    pub request_hash: String,
    pub calendar_proof_id: String,
    pub observed_rows: usize,
    pub observed_rows_hash: String,
    pub proof_kind: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeriesLedgerSeries {
    pub asset: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub eligibility: EligibilityEvidence,
    pub store_ref: String,
    pub dates: Vec<SeriesDateEntry>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReconcileLimits {
    pub max_series: usize,
    pub max_bytes: u64,
    pub max_entries: usize,
    pub max_wall_seconds: u64,
}

impl ReconcileLimits {
    pub(crate) fn from_env() -> Self {
        Self {
            max_series: env_usize("N1_RECONCILE_MAX_SERIES", 100_000).clamp(1, 200_000),
            max_bytes: env_u64("N1_RECONCILE_MAX_BYTES", 8 * 1024 * 1024 * 1024)
                .clamp(1024 * 1024, 32 * 1024 * 1024 * 1024),
            max_entries: env_usize("N1_RECONCILE_MAX_ENTRIES", 1_000_000).clamp(1, 2_000_000),
            max_wall_seconds: env_u64("N1_RECONCILE_MAX_WALL_SECONDS", 600).clamp(10, 1_800),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeriesScanStats {
    pub files_discovered: usize,
    pub series_scanned: usize,
    pub bytes_read: u64,
    pub entries_written: usize,
    pub limits: ReconcileLimits,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeriesDateLedger {
    pub schema_version: u32,
    pub reconciled_at: String,
    pub window_start: String,
    pub window_end: String,
    pub scan_complete: bool,
    pub stats: SeriesScanStats,
    pub series: Vec<SeriesLedgerSeries>,
}

/// Bounded reconciliation result. Callers that need logical rows use the
/// generation-pinned series-ledger reader instead of retaining the publication
/// image returned by the writer.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeriesReconcileSummary {
    pub schema_version: u32,
    pub reconciled_at: String,
    pub window_start: String,
    pub window_end: String,
    pub scan_complete: bool,
    pub stats: SeriesScanStats,
}

#[derive(Clone, Debug, Serialize)]
struct ReconcileFailure {
    schema_version: u32,
    stage: String,
    error_class: String,
    failed_at: String,
    last_good_retained: bool,
    message: String,
}

#[derive(Clone, Debug, Default)]
struct DailyRow {
    row_hash: String,
}

#[derive(Clone, Debug, Default)]
struct ObservedDate {
    rows: usize,
    attributed_rows: usize,
    has_zero_volume: bool,
    row_hashes: Vec<String>,
}

#[derive(Clone, Debug)]
struct SeriesFile {
    key: SeriesKey,
    path: PathBuf,
    store_ref: String,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct SeriesKey {
    asset: String,
    market: String,
    venue: String,
    symbol: String,
    timeframe: String,
    request_market: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct RetainedProviderProof {
    request_date_start: String,
    request_date_end: String,
    request_hash: String,
    response_hash: String,
    raw_response_ref: String,
    end_proof: Option<serde_json::Value>,
}

static STORE_MIGRATION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn store_migration_status() -> &'static str {
    match STORE_MIGRATION.load(std::sync::atomic::Ordering::Acquire) {
        1 => "running",
        2 => "failed",
        _ => "done",
    }
}

#[derive(Debug, PartialEq)]
enum NxtCutoverStartupStatus {
    OfficialLoaded { verified_at: String },
    OfficialUnavailable(String),
    LegacyLoaded { watermark: String },
    LegacyUnavailable(String),
}

/// v4 `official` cutover files carry no `watermark`; only v3 files go through
/// the legacy loader.
fn classify_nxt_cutover_startup(root: &Path) -> NxtCutoverStartupStatus {
    let is_official = fs::read(root.join("shared/market-calendar/nxt-cutover.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .is_some_and(|b| b["schema_version"] == 4 || b["mode"] == "official");
    if is_official {
        return match crate::official_calendar::binding(root) {
            Ok(b) => NxtCutoverStartupStatus::OfficialLoaded {
                verified_at: b["verified_at"].as_str().unwrap_or_default().to_string(),
            },
            Err(e) => NxtCutoverStartupStatus::OfficialUnavailable(e.to_string()),
        };
    }
    match calendar_contract::load_cutover(root) {
        Ok(c) => NxtCutoverStartupStatus::LegacyLoaded { watermark: c.watermark.to_string() },
        Err(e) => NxtCutoverStartupStatus::LegacyUnavailable(e.to_string()),
    }
}

pub fn bootstrap(state: Arc<EngineState>) {
    use crate::candle_store::collection_gate as gate;
    let Ok(_bootstrap) = gate::enter_named_writer(&state.data_root, "integrity_bootstrap") else {
        return;
    };
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "integrity_reconcile");
    let data_root = state.data_root.clone();
    match classify_nxt_cutover_startup(Path::new(&data_root)) {
        NxtCutoverStartupStatus::OfficialLoaded { verified_at } => {
            tracing::info!(mode = "official", verified_at = %verified_at, "NXT official calendar binding loaded")
        }
        NxtCutoverStartupStatus::OfficialUnavailable(e) => {
            tracing::info!("NXT official calendar binding unavailable: {e}")
        }
        NxtCutoverStartupStatus::LegacyLoaded { watermark } => {
            tracing::info!(watermark = %watermark, "NXT cutover metadata loaded")
        }
        NxtCutoverStartupStatus::LegacyUnavailable(e) => {
            tracing::info!("NXT calendar unavailable until verified cutover: {e}")
        }
    }
    if gate::is_shutting_down(&data_root) {
        return;
    }
    let market = match load_market_calendar(&data_root) {
        Ok(ledger) => Some(ledger),
        Err(error) => {
            if error.is::<gate::ShuttingDown>() || gate::is_shutting_down(&data_root) {
                tracing::info!("N1 integrity bootstrap interrupted by shutdown; next boot will continue");
                return;
            }
            let _ = record_reconcile_failure(&data_root, "market_calendar", &error);
            tracing::error!("N1 market calendar reconcile failed; last good retained: {error:#}");
            load_market_calendar(&data_root).ok()
        }
    };

    if gate::is_shutting_down(&data_root) {
        return;
    }

    // N7-D applies durable CSV transactions to this checkpoint. Presence is an
    // O(1) bootstrap decision, not permission to deserialize a 399 MB projection
    // or walk every CSV just to prove that a listener can answer health probes.
    let series_selection =
        crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(&data_root))
            .and_then(|h| h.try_read_view())
            .map(|v| v.selection());
    if matches!(
        series_selection,
        Ok(crate::series_ledger_store::StoreSelection::NoStore)
    ) {
        STORE_MIGRATION.store(1, std::sync::atomic::Ordering::Release);
        let requests = state.candle_ingestion.snapshot();
        let series_root = data_root.clone();
        tokio::task::spawn_blocking(move || {
            let Ok(_bootstrap) = gate::enter_named_writer(&series_root, "integrity_bootstrap") else {
                STORE_MIGRATION.store(0, std::sync::atomic::Ordering::Release);
                return;
            };
            // A genuinely empty root starts as physical-v2; only an existing
            // legacy store (CSV present) falls through to the old scan.
            match crate::series_ledger_store::initialize_empty_new_store(
                Path::new(&series_root),
                Utc::now(),
                ReconcileLimits::from_env(),
            ) {
                Ok(true) => {
                    STORE_MIGRATION.store(0, std::sync::atomic::Ordering::Release);
                    return;
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::error!("fresh series ledger initialization failed: {error}");
                    STORE_MIGRATION.store(2, std::sync::atomic::Ordering::Release);
                    return;
                }
            }
            let Some(market) = market else {
                STORE_MIGRATION.store(2, std::sync::atomic::Ordering::Release);
                return;
            };
            if let Err(error) = bootstrap_recent_series(
                &series_root,
                &market,
                &requests,
                Utc::now(),
                ReconcileLimits::from_env(),
            ) {
                if error.is::<gate::ShuttingDown>() {
                    STORE_MIGRATION.store(0, std::sync::atomic::Ordering::Release);
                    return;
                }
                let _ = record_reconcile_failure(&series_root, "series_date", &error);
                tracing::error!(
                    "N1 series-date startup reconcile failed; last good retained: {error:#}"
                );
                STORE_MIGRATION.store(2, std::sync::atomic::Ordering::Release);
            } else {
                STORE_MIGRATION.store(0, std::sync::atomic::Ordering::Release);
            }
        });
    } else {
        tracing::info!("N1 series-date checkpoint retained; startup full-store scan skipped");
    }

    // Tests must not fetch the public calendar; production keeps the producer.
    if !cfg!(test) && !gate::is_shutting_down(&data_root) {
        crate::official_calendar::import::producer::start(data_root);
    }
}

pub(crate) const CALENDAR_EVIDENCE_INDEX_SYMBOLS: [&str; 3] = ["001", "101", "301"];

#[cfg(test)]
async fn reconcile_calendar_poll_once<R: Send + 'static>(
    root: &Path,
    reconcile: impl FnOnce() -> R + Send + 'static,
) -> (
    Option<Vec<std::time::SystemTime>>,
    Result<R, tokio::task::JoinError>,
) {
    // Keep the exact revision observed before the blocking reconciliation. A
    // writer that updates a CSV while it runs must wake the next 30s poll.
    let revision = calendar_seed_revision(root);
    (revision, tokio::task::spawn_blocking(reconcile).await)
}

#[cfg(test)]
fn calendar_seed_revision(root: &Path) -> Option<Vec<std::time::SystemTime>> {
    let mut paths = vec![
        root.join("nxt-archiver/calendar-rule-projection.json"),
        root.join("nxt-archiver/official-calendar.json"),
        root.join("shared/market-calendar/nxt-cutover.json"),
    ];
    paths.extend(
        CALENDAR_EVIDENCE_INDEX_SYMBOLS
            .map(|symbol| root.join(format!("candle-store/index/krx/D/{symbol}.csv"))),
    );
    Some(
        paths
            .iter()
            .map(|path| {
                fs::metadata(path)
                    .and_then(|metadata| metadata.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
            })
            .collect(),
    )
}

pub fn reconcile_market_calendar(
    data_root: &str,
    now: DateTime<Utc>,
) -> Result<MarketCalendarLedger> {
    let root = Path::new(data_root);
    // Defense for retained operator/legacy callers: never regenerate an imported ledger.
    if root.join("shared/market-calendar/import/state.json").exists()
        || read_market_calendar_inputs(data_root).is_ok_and(|l| l.entries.iter().any(crate::official_calendar::import::tagged))
    {
        return load_market_calendar(data_root);
    }
    let mut entries = BTreeMap::<(String, String, String), MarketCalendarEntry>::new();

    for (date, hashes) in index_intersection_with_missing(
        &CALENDAR_EVIDENCE_INDEX_SYMBOLS
            .map(|symbol| root.join(format!("candle-store/index/krx/D/{symbol}.csv"))),
        None,
        crate::official_calendar::binding(root).is_ok(),
    )? {
        let refs = CALENDAR_EVIDENCE_INDEX_SYMBOLS
            .iter()
            .map(|symbol| format!("candle-store/index/krx/D/{symbol}.csv"))
            .collect();
        let proof = calendar_proof("ls_kr_index_three_way_intersection", refs, hashes);
        merge_calendar_evidence(
            &mut entries,
            MarketCalendarEntry {
                basis: String::new(),
                market: "kr".into(),
                venue: "krx".into(),
                date,
                state: CalendarState::ConfirmedOpen,
                source: "ls:kr-index-three-way-intersection".into(),
                proof,
                boundary_overrides: None,
                holiday_observation: None,
            },
        );
    }

    for (date, hashes) in index_intersection_with_missing(
        &[
            root.join("candle-store/index/us/D/SPI@SPX.csv"),
            root.join("candle-store/index/us/D/DJI@DJI.csv"),
        ],
        Some("20120101"),
        crate::official_calendar::binding(root).is_ok(),
    )? {
        let refs = vec![
            "candle-store/index/us/D/SPI@SPX.csv".to_string(),
            "candle-store/index/us/D/DJI@DJI.csv".to_string(),
        ];
        let proof = calendar_proof("ls_us_spx_dji_intersection", refs, hashes);
        entries.insert(
            ("us".into(), "regular".into(), date.clone()),
            MarketCalendarEntry {
                basis: String::new(),
                market: "us".into(),
                venue: "regular".into(),
                date,
                state: CalendarState::ConfirmedOpen,
                source: "ls:SPX-DJI-intersection".into(),
                proof,
                boundary_overrides: None,
                holiday_observation: None,
            },
        );
    }

    let mut accumulator = CalendarAccumulator::default();
    accumulator.extend(entries.into_values());
    collect_kr_provider_evidence(root, &mut accumulator)?;
    for collect in [
        apply_us_provider_cache,
        apply_finnhub_holiday_cache,
        apply_nxt_calendar,
        crate::calendar_rules::collect_rule_projection,
    ] {
        let mut family = BTreeMap::new();
        collect(root, &mut family)?;
        accumulator.extend(family.into_values());
    }
    weekend_rules::collect(root, now, &mut accumulator)?;
    let mut entries = accumulator.finalize();
    crate::official_calendar::collect(root, now, &mut entries)?;
    crate::calendar_rules::record_resolved_mismatches(root, &entries)?;
    if entries.is_empty() {
        return Err(anyhow!("no valid market-calendar evidence was found"));
    }
    let ledger = MarketCalendarLedger {
        schema_version: MARKET_LEDGER_WRITE_VERSION,
        writer_revision: HOLIDAY_WRITER_REVISION.into(),
        generated_at: now.to_rfc3339(),
        entries: entries.into_values().collect(),
    };
    write_market_ledger(
        root,
        &ledger,
        env_u64(
            "N1_MARKET_LEDGER_MAX_BYTES",
            calendar_contract::MAX_MARKET_BYTES,
        ),
        env_usize(
            "N1_MARKET_LEDGER_MAX_ENTRIES",
            calendar_contract::MAX_MARKET_ENTRIES,
        ),
    )?;
    Ok(ledger)
}

fn index_intersection(
    paths: &[PathBuf],
    minimum_date: Option<&str>,
) -> Result<BTreeMap<String, Vec<String>>> {
    index_intersection_with_missing(paths, minimum_date, false)
}
fn index_intersection_with_missing(
    paths: &[PathBuf],
    minimum_date: Option<&str>,
    allow_absent: bool,
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        sources.push(match read_valid_daily_rows(path) {
            Ok(rows) => rows,
            Err(error)
                if allow_absent
                    && error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                BTreeMap::new()
            }
            Err(error) => return Err(error),
        });
    }
    let Some(first) = sources.first() else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for (date, row) in first {
        if minimum_date.is_some_and(|minimum| date.as_str() < minimum) {
            continue;
        }
        let mut hashes = vec![row.row_hash.clone()];
        let mut present = true;
        for source in sources.iter().skip(1) {
            if let Some(other) = source.get(date) {
                hashes.push(other.row_hash.clone());
            } else {
                present = false;
                break;
            }
        }
        if present {
            out.insert(date.clone(), hashes);
        }
    }
    Ok(out)
}

fn read_valid_daily_rows(path: &Path) -> Result<BTreeMap<String, DailyRow>> {
    let file = replay_cache::open(path)
        .with_context(|| format!("open calendar seed {}", path.display()))?;
    let mut rows = BTreeMap::new();
    for (line_number, line) in BufReader::new(file).lines().enumerate() {
        let line = line.with_context(|| format!("read {}", path.display()))?;
        let values = line.split(',').collect::<Vec<_>>();
        if !matches!(values.len(), 6 | 10) {
            return Err(anyhow!(
                "invalid calendar seed row {}:{}",
                path.display(),
                line_number + 1
            ));
        }
        let timestamp = values[0].parse::<i64>()?;
        let numbers = values[1..6]
            .iter()
            .map(|value| value.parse::<f64>())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if numbers[..4]
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
            || !numbers[4].is_finite()
            || numbers[4] < 0.0
        {
            return Err(anyhow!(
                "invalid calendar seed OHLCV {}:{}",
                path.display(),
                line_number + 1
            ));
        }
        let date = DateTime::from_timestamp(timestamp, 0)
            .ok_or_else(|| anyhow!("invalid seed timestamp {timestamp}"))?
            .format("%Y%m%d")
            .to_string();
        if rows.contains_key(&date) {
            return Err(anyhow!(
                "duplicate calendar seed date {}:{}",
                path.display(),
                date
            ));
        }
        rows.insert(
            date.clone(),
            DailyRow {
                row_hash: sha256_hex(line.as_bytes()),
            },
        );
    }
    Ok(rows)
}

fn collect_kr_provider_evidence(root: &Path, accumulator: &mut CalendarAccumulator) -> Result<()> {
    for (reference, record) in read_provider_records(root, "kis-kr")? {
        if valid_yyyymmdd(&record.date) {
            accumulator.extend(kr_provider::entries(root, &reference, &record)?);
        }
    }
    Ok(())
}

fn apply_us_provider_cache(
    root: &Path,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let kis = read_provider_records(root, "kis-us")?
        .into_iter()
        .map(|item| (item.1.date.clone(), item))
        .collect::<BTreeMap<_, _>>();
    let ls = read_provider_records(root, "ls-us")?
        .into_iter()
        .map(|item| (item.1.date.clone(), item))
        .collect::<BTreeMap<_, _>>();
    let dates = kis
        .keys()
        .chain(ls.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    for date in dates {
        if !valid_yyyymmdd(&date) {
            continue;
        }
        let observations = [kis.get(&date), ls.get(&date)]
            .into_iter()
            .flatten()
            .map(|(record_ref, record)| (record_ref.clone(), record.clone()))
            .collect::<Vec<_>>();
        // A legacy manifest may claim completion for an LS error payload.
        // Use the reader's raw validation before either open or closed promotion.
        let ls_valid = match ls.get(&date) {
            Some((_, record)) => {
                calendar_resolver::validate_us_provider_raw(root, "ls-us", record)?
            }
            None => false,
        };
        let positive = kis
            .get(&date)
            .is_some_and(|(_, record)| record.schema_ok && record.exact_positive_rows > 0)
            || (ls_valid
                && ls
                    .get(&date)
                    .is_some_and(|(_, record)| record.exact_positive_rows > 0));
        let ls_zero = ls.get(&date).is_some_and(|(_, record)| {
            ls_valid && record.completed && record.error_class.is_empty() && record.exact_positive_rows == 0
        });
        // Positive rows and seed intersections each prove open. LS zero-row
        // evidence remains independent for the final confirmed-conflict resolver.
        let state = if positive {
            CalendarState::ConfirmedOpen
        } else if ls_zero {
            CalendarState::ConfirmedClosed
        } else {
            CalendarState::Unverified
        };
        let proof = provider_calendar_proof("us_exact_date_provider", &observations);
        entries.insert(
            ("us".into(), "regular".into(), date.clone()),
            MarketCalendarEntry {
                basis: String::new(),
                market: "us".into(),
                venue: "regular".into(),
                date,
                state,
                source: if positive {
                    "kis-or-ls:exact-date-positive".into()
                } else if ls_zero {
                    "ls:exact-date-zero".into()
                } else {
                    "ls:unverified".into()
                },
                proof,
                boundary_overrides: None,
                holiday_observation: None,
            },
        );
    }
    Ok(())
}

fn apply_finnhub_holiday_cache(
    root: &Path,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let Some((record_ref, record)) = latest_valid_finnhub_snapshot(root)? else {
        return Ok(());
    };
    for (date, observation) in &record.holiday_observations {
        let state = if observation.kind == "full_close" {
            CalendarState::ConfirmedClosed
        } else {
            CalendarState::Unverified
        };
        let proof = provider_calendar_proof(
            if state == CalendarState::ConfirmedClosed {
                "finnhub_explicit_full_close"
            } else {
                "finnhub_early_close_metadata"
            },
            &[(record_ref.clone(), record.clone())],
        );
        merge_calendar_evidence(
            entries,
            MarketCalendarEntry {
                basis: state.basis().into(),
                market: "us".into(),
                venue: "regular".into(),
                date: date.clone(),
                state,
                source: FINNHUB_HOLIDAY_SOURCE.into(),
                proof,
                boundary_overrides: None,
                holiday_observation: Some(observation.clone()),
            },
        );
    }
    Ok(())
}

fn finnhub_snapshot_paths(
    iter: impl IntoIterator<Item = std::io::Result<PathBuf>>,
    directory: &Path,
) -> Result<Vec<PathBuf>> {
    iter.into_iter()
        .map(|item| {
            item.with_context(|| {
                format!("iterate Finnhub snapshot directory {}", directory.display())
            })
        })
        .collect()
}

fn latest_valid_finnhub_snapshot(root: &Path) -> Result<Option<(String, ProviderCalendarRecord)>> {
    let directory = root
        .join("shared/market-calendar/provider-cache")
        .join(FINNHUB_HOLIDAY_PROVIDER);
    let iter = match fs::read_dir(&directory) {
        Ok(iter) => iter,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| {
                format!("read Finnhub snapshot directory {}", directory.display())
            })
        }
    };
    let mut valid = Vec::new();
    for path in finnhub_snapshot_paths(iter.map(|item| item.map(|item| item.path())), &directory)? {
        if path.extension().and_then(|value| value.to_str()) != Some("json")
            || path
                .file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.ends_with(".attempt.json"))
        {
            continue;
        }
        let raw = match fs::read(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(e).with_context(|| format!("read Finnhub snapshot {}", path.display()))
            }
        };
        let record = match serde_json::from_slice::<ProviderCalendarRecord>(&raw) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(snapshot=%path.display(), reason=%error, "invalid Finnhub snapshot schema; retain last good");
                continue;
            }
        };
        if path.file_stem().and_then(|value| value.to_str()) != Some(record.date.as_str()) {
            tracing::warn!(snapshot=%path.display(), "invalid Finnhub snapshot date; retain last good");
            continue;
        }
        if let Err(error) = validate_finnhub_snapshot(root, &record) {
            if is_calendar_io_failure(&error) {
                return Err(error)
                    .with_context(|| format!("read Finnhub snapshot evidence {}", path.display()));
            }
            tracing::warn!(snapshot=%path.display(), reason=%error, "invalid Finnhub snapshot; retain last good");
            continue;
        }
        let record_ref = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        valid.push((record.attempted_at.clone(), record_ref, record));
    }
    valid.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    Ok(valid
        .pop()
        .map(|(_, record_ref, record)| (record_ref, record)))
}

// Missing proof files invalidate evidence; actual I/O failures make the reader
// unavailable. Collapsing EACCES/EIO into snapshot absence was rejected.
fn is_calendar_io_failure(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|e| e.downcast_ref::<std::io::Error>())
        .any(|e| e.kind() != std::io::ErrorKind::NotFound)
}

fn validate_finnhub_snapshot(root: &Path, record: &ProviderCalendarRecord) -> Result<()> {
    if record.schema_version != calendar_contract::PROVIDER_CACHE_WRITE_VERSION
        || record.provider != "finnhub"
        || record.market != "us"
        || record.venue != "regular"
        || !valid_yyyymmdd(&record.date)
        || record.endpoint != "/api/v1/stock/market-holiday"
        || record.tr != "finnhub-market-holiday"
        || record.request != BTreeMap::from([("exchange".into(), "US".into())])
        || record.request_hash != finnhub_semantic_request_hash()
        || !record.schema_ok
        || !record.completed
        || !record.error_class.is_empty()
        || record.end_proof != "complete_explicit_date_snapshot"
        || record.holiday_observations.is_empty()
        || record.rows_total != record.holiday_observations.len()
    {
        return Err(anyhow!("invalid Finnhub holiday manifest"));
    }
    let attempted_at = DateTime::parse_from_rfc3339(&record.attempted_at)
        .map_err(|_| anyhow!("invalid Finnhub attempt time"))?;
    if attempted_at
        .with_timezone(&New_York)
        .format("%Y%m%d")
        .to_string()
        != record.date
    {
        return Err(anyhow!("Finnhub attempt/collection date mismatch"));
    }
    let coverage = record
        .coverage
        .as_ref()
        .ok_or_else(|| anyhow!("Finnhub coverage missing"))?;
    validate_holiday_coverage(coverage)?;
    if coverage.observed_at != attempted_at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
        && DateTime::parse_from_rfc3339(&coverage.observed_at).ok() != Some(attempted_at)
    {
        return Err(anyhow!("Finnhub observation/attempt time mismatch"));
    }
    let raw_ref = format!(
        "shared/market-calendar/provider-raw/{}.json",
        record.response_hash
    );
    if record.response_hash.len() != 64 || record.raw_response_ref != raw_ref {
        return Err(anyhow!("Finnhub raw reference mismatch"));
    }
    let raw = replay_cache::read(
        root.join("shared/market-calendar/provider-raw")
            .join(format!("{}.json", record.response_hash)),
    )?;
    if sha256_hex(&raw) != record.response_hash {
        return Err(anyhow!("Finnhub raw hash mismatch"));
    }
    let expected = parse_finnhub_holiday_raw(
        &raw,
        coverage.observed_at.clone(),
        &record.raw_response_ref,
        &record.response_hash,
        &record.request_hash,
    )?;
    if expected.0 != record.holiday_observations || expected.1 != *coverage {
        return Err(anyhow!("Finnhub normalized observation mismatch"));
    }
    Ok(())
}

fn parse_finnhub_holiday_raw(
    raw: &[u8],
    observed_at: String,
    raw_ref: &str,
    raw_hash: &str,
    request_hash: &str,
) -> Result<(BTreeMap<String, HolidayObservation>, HolidayCoverage)> {
    let payload: FinnhubHolidayEnvelope = serde_json::from_slice(raw)?;
    if payload.exchange != "US"
        || payload.timezone != "America/New_York"
        || payload.data.is_empty()
        || payload.data.len() > 1000
    {
        return Err(anyhow!(
            "Finnhub holiday response identity/coverage mismatch"
        ));
    }
    let mut rows = BTreeMap::<String, FinnhubHolidayRow>::new();
    let mut years = BTreeSet::new();
    for row in payload.data {
        let date = NaiveDate::parse_from_str(&row.at_date, "%Y-%m-%d")?;
        if date.format("%Y-%m-%d").to_string() != row.at_date || row.event_name.trim().is_empty() {
            return Err(anyhow!("invalid Finnhub holiday row"));
        }
        if let Some(previous) = rows.get(&row.at_date) {
            if previous.event_name != row.event_name
                || previous.trading_hour != row.trading_hour
                || previous.post_market != row.post_market
            {
                return Err(anyhow!("conflicting Finnhub holiday duplicate"));
            }
            continue;
        }
        if !row.trading_hour.is_empty() {
            let parts = row.trading_hour.split('-').collect::<Vec<_>>();
            if parts.len() != 2
                || NaiveTime::parse_from_str(parts[0], "%H:%M").is_err()
                || NaiveTime::parse_from_str(parts[1], "%H:%M").is_err()
                || parts[0] >= parts[1]
            {
                return Err(anyhow!("invalid Finnhub holiday trading hour"));
            }
        }
        years.insert(date.year());
        rows.insert(row.at_date.clone(), row);
    }
    let coverage = HolidayCoverage {
        coverage_kind: "explicit_dates_only".into(),
        observed_years: years.into_iter().collect(),
        coverage_years: Vec::new(),
        observed_at,
    };
    validate_holiday_coverage(&coverage)?;
    let mut observations = BTreeMap::new();
    for (at_date, row) in rows {
        let regular_close_local = if row.trading_hour.is_empty() {
            None
        } else {
            Some(
                row.trading_hour
                    .split('-')
                    .nth(1)
                    .expect("validated")
                    .into(),
            )
        };
        let mut observation = HolidayObservation {
            kind: if regular_close_local.is_some() {
                "early_close".into()
            } else {
                "full_close".into()
            },
            regular_close_local,
            timezone: payload.timezone.clone(),
            after_close_local: None,
            source: FINNHUB_HOLIDAY_SOURCE.into(),
            proof: HolidayObservationProof {
                proof_id: String::new(),
                raw_response_ref: raw_ref.into(),
                raw_response_hash: raw_hash.into(),
                semantic_request_hash: request_hash.into(),
            },
            coverage: coverage.clone(),
        };
        let date = at_date.replace('-', "");
        observation.proof.proof_id =
            holiday_observation_proof_id("us", "regular", &date, &observation);
        observations.insert(date, observation);
    }
    Ok((observations, coverage))
}

fn validate_holiday_coverage(coverage: &HolidayCoverage) -> Result<()> {
    if coverage.coverage_kind != "explicit_dates_only"
        || !coverage.coverage_years.is_empty()
        || coverage.observed_years.is_empty()
        || coverage
            .observed_years
            .windows(2)
            .any(|years| years[0] >= years[1])
        || coverage
            .observed_years
            .iter()
            .any(|year| !(1900..=9999).contains(year))
        || DateTime::parse_from_rfc3339(&coverage.observed_at)
            .ok()
            .is_none_or(|time| {
                // Go's RFC3339Nano emits UTC Z and strips fractional trailing zeros.
                // Match that canonical form, including sub-millisecond precision.
                let nanos = time
                    .with_timezone(&Utc)
                    .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
                let canonical = format!(
                    "{}Z",
                    nanos
                        .trim_end_matches('Z')
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                );
                canonical != coverage.observed_at
            })
    {
        return Err(anyhow!("invalid holiday coverage"));
    }
    Ok(())
}

fn finnhub_semantic_request_hash() -> String {
    sha256_hex(b"GET\0/api/v1/stock/market-holiday\0exchange=US")
}

fn holiday_observation_proof_id(
    market: &str,
    venue: &str,
    date: &str,
    observation: &HolidayObservation,
) -> String {
    let material = HolidayObservationProofMaterial {
        domain: HOLIDAY_PROOF_DOMAIN,
        market,
        venue,
        date,
        kind: &observation.kind,
        regular_close_local: &observation.regular_close_local,
        timezone: &observation.timezone,
        after_close_local: &observation.after_close_local,
        source: &observation.source,
        raw_response_ref: &observation.proof.raw_response_ref,
        raw_response_hash: &observation.proof.raw_response_hash,
        semantic_request_hash: &observation.proof.semantic_request_hash,
        coverage: &observation.coverage,
    };
    sha256_hex(&serde_json::to_vec(&material).expect("serialize holiday proof"))
}

fn merge_calendar_evidence(
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
    candidate: MarketCalendarEntry,
) {
    let key = (
        candidate.market.clone(),
        candidate.venue.clone(),
        candidate.date.clone(),
    );
    assert!(
        entries.insert(key, candidate).is_none(),
        "provider family emitted duplicate coordinate"
    );
}

fn read_provider_records(
    root: &Path,
    provider: &str,
) -> Result<Vec<(String, ProviderCalendarRecord)>> {
    let directory = root
        .join("shared/market-calendar/provider-cache")
        .join(provider);
    let Ok(iter) = fs::read_dir(&directory) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in iter {
        let path = item?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json")
            || path
                .file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.ends_with(".attempt.json"))
        {
            continue;
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("read calendar provider cache {}", path.display()))?;
        let mut record = serde_json::from_str::<ProviderCalendarRecord>(&raw)
            .with_context(|| format!("parse calendar provider cache {}", path.display()))?;
        if !PROVIDER_CACHE_READ_VERSIONS.contains(&record.schema_version) {
            return Err(anyhow!("unsupported provider cache schema"));
        }
        if record.schema_version == 1 {
            record.boundary_overrides = None;
        }
        let record_ref = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push((record_ref, record));
    }
    out.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(out)
}

fn calendar_proof(
    kind: &str,
    source_refs: Vec<String>,
    source_row_hashes: Vec<String>,
) -> CalendarProof {
    finalize_calendar_proof(CalendarProof {
        official: None,
        proof_id: String::new(),
        kind: kind.to_string(),
        provider_record_refs: Vec::new(),
        raw_response_refs: Vec::new(),
        request_hashes: Vec::new(),
        response_hashes: Vec::new(),
        end_proofs: Vec::new(),
        source_refs,
        source_row_hashes,
    })
}

fn provider_calendar_proof(
    kind: &str,
    observations: &[(String, ProviderCalendarRecord)],
) -> CalendarProof {
    let mut proof = CalendarProof {
        official: None,
        proof_id: String::new(),
        kind: kind.to_string(),
        provider_record_refs: observations.iter().map(|(path, _)| path.clone()).collect(),
        raw_response_refs: observations
            .iter()
            .map(|(_, record)| record.raw_response_ref.clone())
            .filter(|value| !value.is_empty())
            .collect(),
        request_hashes: observations
            .iter()
            .map(|(_, record)| record.request_hash.clone())
            .filter(|value| !value.is_empty())
            .collect(),
        response_hashes: observations
            .iter()
            .map(|(_, record)| record.response_hash.clone())
            .filter(|value| !value.is_empty())
            .collect(),
        end_proofs: observations
            .iter()
            .map(|(_, record)| record.end_proof.clone())
            .filter(|value| !value.is_empty())
            .collect(),
        source_refs: observations
            .iter()
            .map(|(_, record)| format!("{}:{}", record.provider, record.date))
            .collect(),
        source_row_hashes: Vec::new(),
    };
    sort_dedup_proof(&mut proof);
    finalize_calendar_proof(proof)
}

fn combine_calendar_proofs_kind(
    kind: &str,
    left: &CalendarProof,
    right: &CalendarProof,
) -> CalendarProof {
    let mut proof = CalendarProof {
        official: None,
        proof_id: String::new(),
        kind: kind.into(),
        provider_record_refs: left
            .provider_record_refs
            .iter()
            .chain(&right.provider_record_refs)
            .cloned()
            .collect(),
        raw_response_refs: left
            .raw_response_refs
            .iter()
            .chain(&right.raw_response_refs)
            .cloned()
            .collect(),
        request_hashes: left
            .request_hashes
            .iter()
            .chain(&right.request_hashes)
            .cloned()
            .collect(),
        response_hashes: left
            .response_hashes
            .iter()
            .chain(&right.response_hashes)
            .cloned()
            .collect(),
        end_proofs: left
            .end_proofs
            .iter()
            .chain(&right.end_proofs)
            .cloned()
            .collect(),
        source_refs: left
            .source_refs
            .iter()
            .chain(&right.source_refs)
            .cloned()
            .collect(),
        source_row_hashes: left
            .source_row_hashes
            .iter()
            .chain(&right.source_row_hashes)
            .cloned()
            .collect(),
    };
    sort_dedup_proof(&mut proof);
    finalize_calendar_proof(proof)
}

fn sort_dedup_proof(proof: &mut CalendarProof) {
    for values in [
        &mut proof.provider_record_refs,
        &mut proof.raw_response_refs,
        &mut proof.request_hashes,
        &mut proof.response_hashes,
        &mut proof.end_proofs,
        &mut proof.source_refs,
        &mut proof.source_row_hashes,
    ] {
        values.sort();
        values.dedup();
    }
}

fn finalize_calendar_proof(mut proof: CalendarProof) -> CalendarProof {
    proof.proof_id = String::new();
    proof.proof_id = sha256_hex(&serde_json::to_vec(&proof).expect("serialize calendar proof"));
    proof
}

pub fn load_market_calendar(data_root: &str) -> Result<MarketCalendarLedger> {
    // Public callers can mutate their copy without changing the cached authority.
    Ok((*replay_cache::load(data_root)?).clone())
}

// U11 captures raw dependency identity before the existing authoritative replay.
// Splitting the reader preserves one bounded parse and the public reader semantics.
pub(crate) fn read_market_calendar_inputs(data_root: &str) -> Result<MarketCalendarLedger> {
    let mut raw = String::new();
    replay_cache::open(market_ledger_path(Path::new(data_root)))?
        .take(calendar_contract::MAX_MARKET_BYTES + 1)
        .read_to_string(&mut raw)?;
    if raw.len() as u64 > calendar_contract::MAX_MARKET_BYTES {
        return Err(anyhow!("market calendar byte cap"));
    }
    #[cfg(test)]
    replay_cache::pause_after_read_hook(&market_ledger_path(Path::new(data_root)));
    let mut ledger = serde_json::from_str::<MarketCalendarLedger>(&raw)?;
    if ledger.entries.len() > calendar_contract::MAX_MARKET_ENTRIES {
        return Err(anyhow!("market calendar entry cap"));
    }
    if !MARKET_LEDGER_READ_VERSIONS.contains(&ledger.schema_version) {
        return Err(anyhow!("unsupported market calendar ledger schema"));
    }
    if ledger.schema_version < 3 && ledger.entries.iter().any(crate::official_calendar::tagged) {
        return Err(anyhow!("official evidence requires ledger schema 3"));
    }
    if ledger.schema_version == 1 {
        for entry in &mut ledger.entries {
            entry.boundary_overrides = None;
            entry.holiday_observation = None;
        }
        ledger.writer_revision.clear();
        return Ok(ledger);
    }
    Ok(ledger)
}

fn replay_market_calendar(data_root: &str, ledger: &mut MarketCalendarLedger) -> Result<()> {
    if ledger.schema_version == 1 {
        return crate::official_calendar::replay(Path::new(data_root),ledger);
    }
    let root = Path::new(data_root);
    for (index, entry) in ledger.entries.iter_mut().enumerate() {
        if index % 64 == 0 && crate::candle_store::collection_gate::is_shutting_down(data_root) {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        if weekend_rules::tagged(entry)
            || kr_provider::tagged(entry)
            || entry.holiday_observation.is_some()
            || entry.proof.provider_record_refs.iter().any(|r| {
                r.contains(FINNHUB_HOLIDAY_PROVIDER)
                    || r.starts_with("shared/market-calendar/provider-cache/ls-us/")
            })
        {
            *entry = replay_holiday_entry(root, entry, &ledger.writer_revision)?;
        }
    }
    if crate::candle_store::collection_gate::is_shutting_down(data_root) {
        return Err(crate::candle_store::collection_gate::ShuttingDown.into());
    }
    crate::official_calendar::replay(root, ledger)?;
    Ok(())
}

pub(crate) fn replay_official_observation(
    root: &Path,
    e: &MarketCalendarEntry,
    writer: &str,
) -> Result<MarketCalendarEntry> {
    if crate::official_calendar::tagged(e) {
        return Err(anyhow!("nested official observation"));
    }
    let replayed=replay_holiday_entry(root,e,writer)?;
    validate_boundary(&Contract::load()?,&replayed)?;
    Ok(replayed)
}

fn validate_holiday_observation(
    root: &Path,
    market: &str,
    venue: &str,
    date: &str,
    observation: &HolidayObservation,
) -> Result<()> {
    if market != "us"
        || venue != "regular"
        || !valid_yyyymmdd(date)
        || observation.source != FINNHUB_HOLIDAY_SOURCE
        || observation.timezone != "America/New_York"
        || observation.after_close_local.is_some()
        || observation.proof.semantic_request_hash != finnhub_semantic_request_hash()
    {
        return Err(anyhow!("holiday observation identity mismatch"));
    }
    match (
        observation.kind.as_str(),
        observation.regular_close_local.as_deref(),
    ) {
        ("full_close", None) => {}
        ("early_close", Some(clock))
            if NaiveTime::parse_from_str(clock, "%H:%M")
                .is_ok_and(|parsed| parsed.format("%H:%M").to_string() == clock) => {}
        _ => return Err(anyhow!("invalid holiday observation clock")),
    }
    validate_holiday_coverage(&observation.coverage)?;
    let hash = &observation.proof.raw_response_hash;
    let expected_ref = format!("shared/market-calendar/provider-raw/{hash}.json");
    if hash.len() != 64 || observation.proof.raw_response_ref != expected_ref {
        return Err(anyhow!("holiday raw reference mismatch"));
    }
    let raw = replay_cache::read(
        root.join("shared/market-calendar/provider-raw")
            .join(format!("{hash}.json")),
    )?;
    if sha256_hex(&raw) != *hash {
        return Err(anyhow!("holiday raw hash mismatch"));
    }
    let expected = parse_finnhub_holiday_raw(
        &raw,
        observation.coverage.observed_at.clone(),
        &observation.proof.raw_response_ref,
        hash,
        &observation.proof.semantic_request_hash,
    )?
    .0
    .remove(date)
    .ok_or_else(|| anyhow!("holiday date absent from raw"))?;
    if expected != *observation
        || holiday_observation_proof_id(market, venue, date, observation)
            != observation.proof.proof_id
    {
        return Err(anyhow!("holiday observation proof mismatch"));
    }
    Ok(())
}

pub fn query_market_calendar(
    data_root: &str,
    market: &str,
    venue: Option<&str>,
    date: &str,
    now: DateTime<Utc>,
) -> Result<MarketCalendarQueryResponse> {
    let market = market.trim().to_ascii_lowercase();
    let compact_date = date.trim().replace('-', "");
    if !valid_yyyymmdd(&compact_date) {
        return Err(anyhow!(
            "invalid_request: date must be YYYYMMDD or YYYY-MM-DD"
        ));
    }
    let venue = match (market.as_str(), venue.map(str::trim)) {
        ("kr", Some("krx")) => "krx",
        ("kr", Some("nxt")) => "nxt",
        ("kr", _) => return Err(anyhow!("invalid_request: KR venue is required")),
        ("us", None | Some("") | Some("regular")) => "regular",
        ("us", _) => return Err(anyhow!("invalid_request: US venue must be regular")),
        _ => return Err(anyhow!("invalid_request: unsupported market")),
    };
    let ledger = replay_cache::load(data_root)?;
    let mut matching = ledger.entries.iter().filter(|entry| {
        entry.market == market && entry.venue == venue && entry.date == compact_date
    });
    let entry = matching.next();
    if matching.next().is_some() {
        return Err(anyhow!("duplicate market calendar coordinate"));
    }
    let root = Path::new(data_root);
    let (snapshot_coverage, snapshot_observed_at, refresh_status) = if market == "us" {
        finnhub_query_freshness(root, now)?
    } else {
        let years = ledger
            .entries
            .iter()
            .filter(|entry| entry.market == market && entry.venue == venue)
            .filter(|entry| valid_yyyymmdd(&entry.date))
            .filter_map(|entry| entry.date[..4].parse::<i32>().ok())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        (
            (!years.is_empty()).then(|| HolidayCoverage {
                coverage_kind: "canonical_ledger_dates".into(),
                observed_years: years,
                coverage_years: Vec::new(),
                observed_at: ledger.generated_at.clone(),
            }),
            (!ledger.generated_at.is_empty()).then(|| ledger.generated_at.clone()),
            "validated".into(),
        )
    };
    let Some(entry) = entry else {
        return Ok(MarketCalendarQueryResponse {
            state: CalendarState::Unverified,
            basis: "unverified".into(),
            reason: "evidence_absent".into(),
            proof: None,
            observed_at: snapshot_observed_at,
            coverage: snapshot_coverage,
            refresh_status,
            holiday_observation: None,
            official_schedule: None,
        });
    };
    let reason = if entry.proof.kind == "calendar_evidence_conflict" {
        "evidence_conflict"
    } else if entry.source == "finnhub:invalid-holiday-observation" {
        "holiday_observation_invalid"
    } else if entry
        .holiday_observation
        .as_ref()
        .is_some_and(|observation| observation.kind == "full_close")
    {
        "explicit_holiday"
    } else if entry.state == CalendarState::RuleProjectedClosed
        || entry.state == CalendarState::RuleProjectedOpen
    {
        "annual_rule_projection"
    } else if entry.state == CalendarState::Unverified {
        "evidence_incomplete"
    } else {
        "calendar_evidence"
    };
    let coverage = entry
        .holiday_observation
        .as_ref()
        .map(|observation| observation.coverage.clone())
        .or(snapshot_coverage);
    let observed_at = entry
        .holiday_observation
        .as_ref()
        .map(|observation| observation.coverage.observed_at.clone())
        .or(snapshot_observed_at);
    Ok(MarketCalendarQueryResponse {
        state: entry.state,
        basis: entry.state.basis().into(),
        reason: reason.into(),
        proof: Some(entry.proof.clone()),
        observed_at,
        coverage,
        refresh_status,
        holiday_observation: entry.holiday_observation.clone(),
        official_schedule: if crate::official_calendar::tagged(entry) {
            Some(crate::official_calendar::query_health(root, entry, now))
        } else {
            None
        },
    })
}

fn finnhub_query_freshness(
    root: &Path,
    now: DateTime<Utc>,
) -> Result<(Option<HolidayCoverage>, Option<String>, String)> {
    let snapshot = latest_valid_finnhub_snapshot(root)?;
    let coverage = snapshot
        .as_ref()
        .and_then(|(_, record)| record.coverage.clone());
    let observed_at = coverage
        .as_ref()
        .map(|coverage| coverage.observed_at.clone());
    let stale = observed_at
        .as_ref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .is_none_or(|observed| {
            now.signed_duration_since(observed.with_timezone(&Utc)) > chrono::Duration::hours(48)
        });
    let status_path = root.join("shared/market-calendar/provider-status/finnhub-us-holiday.json");
    let status_raw = match fs::read(&status_path) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("read Finnhub refresh status"),
    };
    let failed_after_last_good = status_raw
        .and_then(|raw| serde_json::from_slice::<CalendarProviderStatus>(&raw).ok())
        .filter(|status| {
            status.schema_version == 1
                && status.provider == FINNHUB_HOLIDAY_PROVIDER
                && status.status == "unavailable"
        })
        .and_then(|status| DateTime::parse_from_rfc3339(&status.attempted_at).ok())
        .is_some_and(|failed| {
            observed_at
                .as_ref()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .is_none_or(|observed| failed > observed)
        });
    let refresh_status = if failed_after_last_good {
        "failed_last_good"
    } else if stale {
        "stale"
    } else {
        "fresh"
    };
    Ok((coverage, observed_at, refresh_status.into()))
}

/// Public exact-axis seam for N2: errors are Unavailable reasons, never normal
/// windows or another venue's state. Legacy series reconcile is separate.
pub fn market_date_entry(
    data_root: &str,
    market: &str,
    venue: &str,
    date: &str,
) -> Result<MarketCalendarEntry> {
    if !valid_yyyymmdd(date) {
        return Err(anyhow!("invalid calendar date"));
    }
    let ledger = replay_cache::load(data_root)?;
    let mut matches = ledger
        .entries
        .iter()
        .filter(|e| e.market == market && e.venue == venue && e.date == date);
    let entry = matches
        .next()
        .ok_or_else(|| anyhow!("calendar_unverified"))?
        .clone();
    if matches.next().is_some() {
        return Err(anyhow!("duplicate calendar date"));
    }
    if (market, venue) == ("kr", "nxt") && !crate::official_calendar::import::tagged(&entry) {
        let official = crate::official_calendar::binding(Path::new(data_root)).is_ok();
        let legacy = calendar_contract::load_cutover(Path::new(data_root)).ok();
        if !official && legacy.is_none_or(|c| date > c.watermark.as_str()) {
            return Err(anyhow!("nxt_calendar_unready"));
        }
    }
    if !(entry.state.is_confirmed() || crate::official_calendar::admitted(&entry))
        || entry.proof.proof_id.is_empty()
    {
        return Err(anyhow!("calendar_unverified"));
    }
    if market == "kr"
        && venue == "nxt"
        && crate::official_calendar::binding(Path::new(data_root)).is_ok()
        && !crate::official_calendar::admitted(&entry)
    {
        return Err(anyhow!("official date unverified"));
    }
    validate_boundary(&Contract::load()?, &entry)?;
    Ok(entry)
}

/// N2 boundary consumer seam. Legacy index/provider dates prove that a market
/// opened, but contain no exchange-wide boundary history. Returning ordinary
/// windows for those dates was rejected: it invents hours on early-close days.
/// Date-only consumers retain the existing KRX/US source contract above.
#[allow(dead_code)] // N2 will consume this seam after its slot derivation ships.
pub fn market_boundary_entry(
    data_root: &str,
    market: &str,
    venue: &str,
    date: &str,
) -> Result<MarketCalendarEntry> {
    let entry = market_date_entry(data_root, market, venue, date)?;
    if entry.state.is_open() && crate::official_calendar::tagged(&entry) {
        crate::official_calendar::windows(&entry, &Contract::load()?)?;
    } else if entry.state == CalendarState::ConfirmedOpen
        && entry.boundary_overrides.is_none()
        && (market, venue) != ("kr", "nxt")
    {
        return Err(anyhow!("boundary_history_unverified"));
    }
    Ok(entry)
}

// N2 snapshot readers reuse this validator instead of duplicating N1 proof rules.
pub(crate) fn validate_boundary(contract: &Contract, e: &MarketCalendarEntry) -> Result<()> {
    if crate::official_calendar::import::tagged(e) && !crate::official_calendar::admitted(e) {
        return Err(anyhow!("calendar_unverified"));
    }
    if let Some(b) = &e.boundary_overrides {
        if !e.state.is_open() || e.proof.source_refs.len() != e.proof.source_row_hashes.len() {
            return Err(anyhow!("invalid boundary evidence"));
        }
        let pairs = e
            .proof
            .source_refs
            .iter()
            .cloned()
            .zip(e.proof.source_row_hashes.iter().cloned())
            .collect::<Vec<_>>();
        contract.validate(&e.market, &e.venue, &e.date, b, &pairs)?;
    }
    Ok(())
}

pub(crate) fn write_market_ledger(
    root: &Path,
    ledger: &MarketCalendarLedger,
    max_bytes: u64,
    max_entries: usize,
) -> Result<()> {
    // v3 adds official evidence; it does not retire v2's new-write guards.
    // Metadata-free persisted v2 remains a reader compatibility case only.
    if matches!(ledger.schema_version, 2 | 3)
        && ledger.writer_revision != HOLIDAY_WRITER_REVISION
    {
        return Err(anyhow!(
            "market ledger writer revision is below N14-A minimum"
        ));
    }
    if ledger.schema_version < 3 && ledger.entries.iter().any(crate::official_calendar::tagged) {
        return Err(anyhow!("official evidence requires schema 3"));
    }
    let contract = Contract::load()?;
    let mut seen = BTreeSet::new();
    for e in &ledger.entries {
        if !seen.insert((&e.market, &e.venue, &e.date)) {
            return Err(anyhow!("duplicate market calendar date"));
        }
        // Imported unknowns must be durable denial rows. Reader admission still
        // rejects them; only the writer permits an unverified row with no clock.
        if e.state == CalendarState::Unverified && crate::official_calendar::import::tagged(e) {
            if e.boundary_overrides.is_some() { return Err(anyhow!("unverified import has boundaries")); }
        } else {
            validate_boundary(&contract, e)?;
        }
        if weekend_rules::tagged(e) {
            weekend_rules::restore(e)?;
        }
        if matches!(ledger.schema_version, 2 | 3) {
            if let Some(observation) = &e.holiday_observation {
                validate_holiday_observation(root, &e.market, &e.venue, &e.date, observation)?;
            }
        }
    }
    let mut output = ledger.clone();
    if output.schema_version == 1 {
        output.writer_revision.clear();
        for e in &mut output.entries {
            // v1 cannot expose exceptions as ordinary open dates while waiting
            // for writer cutover. No v2 field may leak through the v1 writer.
            if e.boundary_overrides.take().is_some() {
                e.state = CalendarState::Unverified;
            }
            if e.holiday_observation.take().is_some() && e.source == FINNHUB_HOLIDAY_SOURCE {
                e.state = CalendarState::Unverified;
            }
        }
    }
    if output.entries.len() > max_entries {
        return Err(anyhow!("market ledger entry cap exceeded"));
    }
    let mut bytes = serde_json::to_vec_pretty(&output)?;
    if bytes.len() as u64 + 1 > max_bytes {
        bytes = serde_json::to_vec(&output)?;
        if bytes.len() as u64 + 1 > max_bytes {
            return Err(anyhow!("market ledger byte cap exceeded"));
        }
    }
    let mut replacement = DurableReplace::new(&market_ledger_path(root))?;
    replacement.write_all(&bytes)?;
    replacement.write_all(b"\n")?;
    replacement.commit()
}

#[derive(Deserialize)]
struct NxtCandidate {
    schema_version: u32,
    walk_ids: Vec<String>,
    entries: Vec<MarketCalendarEntry>,
}

const NXT_TRADE_FIELDS: [&str; 13] = [
    "preIsuCnt",
    "preAccTrval",
    "preAccTdQty",
    "mainIsuCnt",
    "mainAccTrval",
    "mainAccTdQty",
    "aftIsuCnt",
    "aftAccTrval",
    "aftAccTdQty",
    "totalIsuCnt",
    "totalAccTrval",
    "totalAccTdQty",
    "mktShr",
];

// Native counterpart of nxt_calendar.page_dates: only zero-trade extras and
// registDt drift are allowed inside one raw response. Page overlap stays fatal.
fn nxt_page_dates(rows: &[serde_json::Value]) -> Result<BTreeSet<String>> {
    let mut selected = BTreeMap::<String, (&serde_json::Value, bool)>::new();
    for row in rows {
        let date = row["aggDd"]
            .as_str()
            .ok_or_else(|| anyhow!("NXT missing date"))?;
        if !valid_yyyymmdd(date) {
            return Err(anyhow!("NXT invalid date"));
        }
        let empty = NXT_TRADE_FIELDS
            .iter()
            .all(|field| row[*field].as_f64() == Some(0.0));
        if let Some((previous, previous_empty)) = selected.get(date) {
            let metadata = |value: &serde_json::Value| {
                value
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(key, _)| {
                        key.as_str() != "registDt" && !NXT_TRADE_FIELDS.contains(&key.as_str())
                    })
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect::<BTreeMap<_, _>>()
            };
            if !(empty || *previous_empty) || metadata(row) != metadata(previous) {
                return Err(anyhow!("NXT duplicate calendar date: conflicting rows"));
            }
            if empty {
                continue;
            }
        }
        selected.insert(date.to_owned(), (row, empty));
    }
    if selected.iter().any(|(date, (_, empty))| {
        *empty
            && rows
                .iter()
                .filter(|row| row["aggDd"].as_str() == Some(date.as_str()))
                .count()
                > 1
    }) {
        return Err(anyhow!("NXT duplicate calendar date: conflicting rows"));
    }
    Ok(selected.into_keys().collect())
}

fn apply_nxt_calendar(
    root: &Path,
    entries: &mut BTreeMap<(String, String, String), MarketCalendarEntry>,
) -> Result<()> {
    let path = root.join("nxt-archiver/calendar-candidate.json");
    let raw = match replay_cache::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let candidate: NxtCandidate = serde_json::from_slice(&raw)?;
    if candidate.schema_version != 2 || candidate.walk_ids.is_empty() {
        return Err(anyhow!("invalid NXT candidate"));
    }
    let contract = Contract::load()?;
    let mut hashes = HashSet::new();
    let mut open_proofs = BTreeMap::<String, BTreeSet<String>>::new();
    for walk_id in &candidate.walk_ids {
        if walk_id.len() != 64 || !walk_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(anyhow!("invalid NXT walk id"));
        }
        let manifest: serde_json::Value = serde_json::from_slice(&replay_cache::read(
            root.join(format!("nxt-archiver/calendar-proofs/{walk_id}.json")),
        )?)?;
        let mut identity = manifest.clone();
        identity
            .as_object_mut()
            .ok_or_else(|| anyhow!("NXT manifest object"))?
            .remove("walk_id");
        if calendar_contract::hash(&[serde_json::to_vec(&identity)?, vec![b'\n']].concat())
            != *walk_id
        {
            return Err(anyhow!("NXT walk identity mismatch"));
        }
        if manifest["walk_id"] != *walk_id
            || !matches!(
                manifest["end_proof"]["kind"].as_str(),
                Some("last_page_empty" | "cursor_exhausted")
            )
        {
            return Err(anyhow!("NXT walk end proof missing"));
        }
        let pages = manifest["pages"]
            .as_array()
            .ok_or_else(|| anyhow!("NXT pages missing"))?;
        if pages.is_empty() {
            return Err(anyhow!("NXT empty walk"));
        }
        let mut row_total = 0;
        let mut walk_dates = BTreeSet::new();
        for (i, page) in pages.iter().enumerate() {
            let h = page["response_hash"]
                .as_str()
                .ok_or_else(|| anyhow!("NXT page hash"))?;
            let raw = read_nxt_raw(root, h)?;
            let payload: serde_json::Value = serde_json::from_slice(&raw)?;
            let rows = payload["dailyInfoList"]
                .as_array()
                .ok_or_else(|| anyhow!("NXT response schema"))?;
            if page["page_index"].as_u64() != Some(i as u64 + 1)
                || page["request"]["pageIndex"].as_u64() != Some(i as u64 + 1)
                || page["row_count"].as_u64() != Some(rows.len() as u64)
            {
                return Err(anyhow!("NXT walk page mismatch"));
            }
            let request = serde_json::json!({"url":manifest["source_url"],"body":page["request"]});
            if calendar_contract::hash(&[serde_json::to_vec(&request)?, vec![b'\n']].concat())
                != page["request_hash"].as_str().unwrap_or("")
            {
                return Err(anyhow!("NXT request hash mismatch"));
            }
            row_total += rows.len();
            for date in nxt_page_dates(rows)? {
                if !walk_dates.insert(date.clone()) {
                    return Err(anyhow!("NXT duplicate walk date"));
                }
                open_proofs.entry(date).or_default().insert(h.to_owned());
            }
            if i + 1 == pages.len() {
                let empty = manifest["end_proof"]["kind"] == "last_page_empty";
                let valid = if empty {
                    rows.is_empty()
                } else {
                    payload["page"].as_u64() == Some(i as u64 + 1)
                        && payload["total"].as_u64() == Some(i as u64 + 1)
                        && payload["records"].as_u64() == Some(row_total as u64)
                        && row_total > 0
                };
                if !valid || manifest["end_proof"]["evidence_response_hash"] != h {
                    return Err(anyhow!("NXT invalid terminal raw"));
                }
            } else if rows.is_empty() {
                return Err(anyhow!("NXT premature empty page"));
            }
            hashes.insert(h.to_owned());
        }
    }
    let mut seen = BTreeSet::new();
    for e in candidate.entries {
        if e.market != "kr"
            || e.venue != "nxt"
            || !valid_yyyymmdd(&e.date)
            || !seen.insert(e.date.clone())
        {
            return Err(anyhow!("NXT duplicate/invalid date"));
        }
        if e.proof.proof_id.is_empty()
            || e.proof.source_refs.len() != e.proof.source_row_hashes.len()
            || (e.state != CalendarState::Unverified && e.proof.source_refs.is_empty())
        {
            return Err(anyhow!("NXT missing proof"));
        }
        for (reference, h) in e.proof.source_refs.iter().zip(&e.proof.source_row_hashes) {
            if reference != &format!("nxt-archiver/calendar-raw/{h}.json") {
                return Err(anyhow!("NXT raw reference mismatch"));
            }
            read_nxt_raw(root, h)?;
        }
        if e.state == CalendarState::ConfirmedClosed
            && !matches!(
                e.proof.kind.as_str(),
                "nxt_holiday_rule"
                    | "nxt_closure_notice"
                    | "nxt_saturday_rule"
                    | "nxt_labour_day_rule"
                    | "nxt_year_end_rule"
            )
        {
            return Err(anyhow!("NXT absence cannot prove closed"));
        }
        if e.state == CalendarState::ConfirmedOpen
            && e.proof.kind == "nxt_daily_list"
            && !e.proof.source_row_hashes.iter().any(|h| {
                hashes.contains(h) && open_proofs.get(&e.date).is_some_and(|p| p.contains(h))
            })
        {
            return Err(anyhow!("NXT open not in walk"));
        }
        validate_boundary(&contract, &e)?;
        entries.insert((e.market.clone(), e.venue.clone(), e.date.clone()), e);
    }
    Ok(())
}
pub(crate) fn read_nxt_raw(root: &Path, h: &str) -> Result<Vec<u8>> {
    if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(anyhow!("invalid NXT raw hash"));
    }
    let raw = replay_cache::read(root.join(format!("nxt-archiver/calendar-raw/{h}.json")))?;
    if calendar_contract::hash(&raw) != h {
        return Err(anyhow!("NXT response hash conflict"));
    }
    Ok(raw)
}

#[allow(dead_code)] // Existing explicit reconciliation API; bootstrap has its own recheck.
pub fn reconcile_recent_series(
    data_root: &str,
    calendar: &MarketCalendarLedger,
    requests: &[IngestionRequest],
    now: DateTime<Utc>,
    limits: ReconcileLimits,
) -> Result<SeriesReconcileSummary> {
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(data_root))?;
    let lease =
        owner.try_exclusive(crate::series_ledger_store::ExclusivePurpose::ReconcileLegacy)?;
    lease.recheck()?;
    reconcile_series_under_lease(data_root, calendar, requests, now, limits, &lease)
}

pub(crate) fn bootstrap_recent_series(
    data_root: &str,
    calendar: &MarketCalendarLedger,
    requests: &[IngestionRequest],
    now: DateTime<Utc>,
    limits: ReconcileLimits,
) -> Result<()> {
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(data_root))?;
    let lease =
        owner.try_exclusive(crate::series_ledger_store::ExclusivePurpose::BootstrapLegacy)?;
    if lease.recheck()? == crate::series_ledger_store::StoreSelection::NoStore {
        reconcile_series_under_lease(data_root, calendar, requests, now, limits, &lease)?;
    }
    Ok(())
}

fn reconcile_series_under_lease(
    data_root: &str,
    calendar: &MarketCalendarLedger,
    requests: &[IngestionRequest],
    now: DateTime<Utc>,
    limits: ReconcileLimits,
    lease: &crate::series_ledger_store::ExclusiveLease,
) -> Result<SeriesReconcileSummary> {
    lease.check_root(Path::new(data_root))?;
    let _writer = SERIES_WRITE_LOCK
        .lock()
        .map_err(|_| anyhow!("series ledger lock poisoned"))?;
    let badrows=if crate::provider_bad_rows::path(data_root).try_exists()? {Some(crate::provider_bad_rows::load(data_root)?)} else {None};
    let started = Instant::now();
    let root = Path::new(data_root);
    let window_end = now.date_naive();
    let window_start = window_end - chrono::Duration::days(RECENT_CALENDAR_DAYS);
    let window_start_text = window_start.format("%Y%m%d").to_string();
    let window_end_text = window_end.format("%Y%m%d").to_string();
    let mut files = Vec::new();
    collect_series_files(
        root,
        &root.join("candle-store"),
        &mut files,
        limits.max_series,
    )?;
    files.sort_by(|left, right| left.store_ref.cmp(&right.store_ref));
    if files.len() > limits.max_series {
        return Err(anyhow!(
            "reconcile series cap exceeded: {} > {}",
            files.len(),
            limits.max_series
        ));
    }
    let files_discovered = files.len();

    let catalog = load_current_catalog(root)?;
    let open_dates = confirmed_open_dates(calendar, &window_start_text, &window_end_text);
    let request_proofs = load_retained_proofs(root, requests)?;
    let mut total_bytes = 0u64;
    let mut entry_count = 0usize;
    let mut daily_zero = HashMap::<String, String>::new();

    // An attributed daily zero row can classify minute absence on either market. Scan only that small daily subset first; retaining every series'
    // parsed month in memory was rejected because the production tree is large.
    for file in files
        .iter()
        .filter(|file| matches!(file.key.asset.as_str(), "equity_kr" | "equity_us") && file.key.timeframe == "D")
    {
        if crate::candle_store::collection_gate::is_shutting_down(data_root) {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        enforce_reconcile_runtime(started, &limits, total_bytes, entry_count)?;
        let scan = scan_series_file(file, window_start, &mut total_bytes, lease)?;
        if total_bytes > limits.max_bytes {
            return Err(anyhow!(
                "reconcile byte cap exceeded: {total_bytes} > {}",
                limits.max_bytes
            ));
        }
        for (date, observed) in &scan.observed {
            if observed.rows == 1 && observed.attributed_rows == 1 && observed.has_zero_volume {
                daily_zero.insert(
                    series_date_identity(&file.key, date),
                    observed_rows_hash(observed),
                );
            }
        }
    }

    // Keep the last-good ledger untouched until every coordinate has passed all
    // bounds and the complete replacement has reached durable storage. Stats
    // follow `series` in the JSON object because their final values are known
    // only after the streaming pass; object member order is not logical state.
    let mut publication = DurableReplace::new(&series_ledger_path(root))?;
    publication.write_all(b"{\"schema_version\":")?;
    serde_json::to_writer(&mut publication, &SERIES_LEDGER_SCHEMA)?;
    publication.write_all(b",\"reconciled_at\":")?;
    serde_json::to_writer(&mut publication, &now.to_rfc3339())?;
    publication.write_all(b",\"window_start\":")?;
    serde_json::to_writer(&mut publication, &window_start_text)?;
    publication.write_all(b",\"window_end\":")?;
    serde_json::to_writer(&mut publication, &window_end_text)?;
    publication.write_all(b",\"scan_complete\":true,\"series\":[")?;
    let mut first_series = true;

    for file in files {
        if crate::candle_store::collection_gate::is_shutting_down(data_root) {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        enforce_reconcile_runtime(started, &limits, total_bytes, entry_count)?;
        let scan = scan_series_file(&file, window_start, &mut total_bytes, lease)?;
        if total_bytes > limits.max_bytes {
            return Err(anyhow!(
                "reconcile byte cap exceeded: {total_bytes} > {}",
                limits.max_bytes
            ));
        }
        let current = catalog_contains(&catalog, &file.key);
        let latest_request = latest_matching_request(requests, &file.key);
        let registered = latest_request.is_some();
        let eligibility = eligibility_evidence(
            &scan,
            current,
            registered,
            &window_start_text,
            &window_end_text,
        );
        let expected = expected_dates_for_series(
            &file.key,
            &open_dates,
            &eligibility,
            window_end,
        )?;
        let mut dated = expected
            .into_iter()
            .map(|date| (date, true))
            .collect::<BTreeMap<_, _>>();
        for date in scan.observed.keys() {
            dated.entry(date.clone()).or_insert(false);
        }
        let mut date_entries = Vec::with_capacity(dated.len());
        for (date, is_expected) in dated {
            if !domestic_periods::intersects(
                &file.key,
                &date,
                &eligibility.eligibility_start_date,
                eligibility.eligibility_end_date.as_deref(),
            )? {
                continue;
            }
            let calendar_proof_id = calendar_key(&file.key).and_then(|(market, venue)| {
                calendar.entries.iter().find(|entry| entry.market == market && entry.venue == venue && entry.date == date)
            }).map(|entry| entry.proof.proof_id.clone()).unwrap_or_default();
            let observed = scan.observed.get(&date);
            let retained_proof = latest_request
                .and_then(|request| request_proofs.get(&request.request_id))
                .and_then(|proofs| proofs.iter().find(|proof| proof_covers(proof, &date)));
            let no_trade_hash = daily_zero.get(&series_date_identity(&file.key, &date));
            let (mut state, mut proof_kind) = series_state(
                &file.key,
                observed,
                latest_request,
                retained_proof,
                no_trade_hash.is_some(),
            );
            let mut provider_bad_rows=Vec::new();
            if observed.is_none_or(|o|o.rows==0) {
                if let Some(doc)=&badrows {
                    let mut unhandled=false;
                    for item in doc.items.values().filter(|i|i.status!=crate::provider_bad_rows::Status::ResolvedByProvider) {
                        let o=&item.observation;
                        if o.symbol!=file.key.symbol || o.period!=file.key.timeframe || o.venue!=file.key.venue {continue;}
                        let matches=if o.period=="1m" && o.market=="us" {o.timestamp.is_some_and(|ts|crate::us_session::at(ts).trading_date.replace('-',"")==date)}
                            else if o.period=="1m" || o.period=="D" {o.date.as_ref().is_some_and(|d|d.replace('-',"")==date)}
                            else {NaiveDate::parse_from_str(&date,"%Y%m%d").ok().and_then(|d|crate::candle_expectations::Timeframe::parse(&o.period).ok().map(|tf|tf.label(d))).is_some_and(|b|crate::provider_bad_rows::bucket(o).ok().flatten()==Some(b))};
                        if matches {provider_bad_rows.push(item.id.clone());unhandled|=item.status==crate::provider_bad_rows::Status::DetectedUnhandled;}
                    }
                    if !provider_bad_rows.is_empty() {state=if unhandled {SeriesDateState::Retry} else {SeriesDateState::Terminal};proof_kind=if unhandled {"provider_row_pending"} else {"provider_row_excluded"}.into();}
                }
            }
            let attempt_count = latest_request.map_or(0, |request| request.attempt);
            let last_error_class = latest_request
                .and_then(|request| request.error.as_ref())
                .map(|error| error.error_class.clone());
            let next_retry_at = (provider_bad_rows.is_empty() && matches!(state, SeriesDateState::Retry | SeriesDateState::Partial))
                .then(|| bounded_next_retry(now, attempt_count, latest_request))
                .transpose()?
                .map(|value| value.to_rfc3339());
            let observed_rows = observed.map_or(0, |value| value.rows);
            let observed_hash = observed.map_or_else(String::new, observed_rows_hash);
            let request_hash = retained_proof
                .map(|proof| proof.request_hash.clone())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| {
                    sha256_hex(
                        format!(
                            "{}|{}|{}|{}|{}|{}",
                            file.key.asset,
                            file.key.market,
                            file.key.venue,
                            file.key.symbol,
                            file.key.timeframe,
                            date
                        )
                        .as_bytes(),
                    )
                });
            let proof_material = serde_json::json!({
                "request_hash": &request_hash,
                "calendar_proof_id": &calendar_proof_id,
                "store_ref": &file.store_ref,
                "observed_rows": observed_rows,
                "observed_rows_hash": &observed_hash,
                "provider_response_hash": retained_proof.map(|proof| proof.response_hash.as_str()).unwrap_or(""),
                "provider_raw_ref": retained_proof.map(|proof| proof.raw_response_ref.as_str()).unwrap_or(""),
                "daily_zero_hash": no_trade_hash,
                "proof_kind": &proof_kind,
                "provider_bad_rows": &provider_bad_rows,
            });
            let proof_id = sha256_hex(&serde_json::to_vec(&proof_material)?);
            date_entries.push(SeriesDateEntry {
                provider_bad_rows,
                trading_date: date,
                state,
                expected: is_expected,
                attempt_count,
                next_retry_at,
                last_error_class,
                proof_id,
                request_hash,
                calendar_proof_id,
                observed_rows,
                observed_rows_hash: observed_hash,
                proof_kind,
            });
            entry_count += 1;
            if entry_count > limits.max_entries {
                return Err(anyhow!(
                    "reconcile entry cap exceeded: {} > {}",
                    entry_count,
                    limits.max_entries
                ));
            }
        }
        if !date_entries.is_empty() {
            let record = SeriesLedgerSeries {
                asset: file.key.asset,
                market: file.key.market,
                venue: file.key.venue,
                symbol: file.key.symbol,
                timeframe: file.key.timeframe,
                eligibility,
                store_ref: file.store_ref,
                dates: date_entries,
            };
            if !first_series {
                publication.write_all(b",")?;
            }
            serde_json::to_writer(&mut publication, &record)?;
            first_series = false;
        }
    }
    let stats = SeriesScanStats {
        files_discovered,
        series_scanned: files_discovered,
        bytes_read: total_bytes,
        entries_written: entry_count,
        limits,
    };
    publication.write_all(b"],\"stats\":")?;
    serde_json::to_writer(&mut publication, &stats)?;
    publication.write_all(b"}\n")?;
    publication.commit()?;
    Ok(SeriesReconcileSummary {
        schema_version: SERIES_LEDGER_SCHEMA,
        reconciled_at: now.to_rfc3339(),
        window_start: window_start_text,
        window_end: window_end_text,
        scan_complete: true,
        stats,
    })
}

#[derive(Clone, Debug, Default)]
struct SeriesScan {
    first_date: Option<String>,
    last_date: Option<String>,
    observed: BTreeMap<String, ObservedDate>,
}

fn collect_series_files(
    root: &Path,
    directory: &Path,
    out: &mut Vec<SeriesFile>,
    cap: usize,
) -> Result<()> {
    let iter = fs::read_dir(directory)
        .with_context(|| format!("read candle-store directory {}", directory.display()))?;
    for item in iter {
        if root
            .to_str()
            .is_some_and(crate::candle_store::collection_gate::is_shutting_down)
        {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        let item = item?;
        let file_type = item.file_type()?;
        if file_type.is_symlink() {
            return Err(anyhow!(
                "series reconcile refuses symlink {}",
                item.path().display()
            ));
        }
        let path = item.path();
        if file_type.is_dir() {
            if item.file_name().to_string_lossy().starts_with('_') {
                continue;
            }
            collect_series_files(root, &path, out, cap)?;
            if out.len() > cap {
                return Ok(());
            }
            continue;
        }
        if path.extension().and_then(|value| value.to_str()) != Some("csv") {
            continue;
        }
        if let Some(key) = series_key_from_path(root, &path) {
            out.push(SeriesFile {
                key,
                store_ref: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                path,
            });
        }
        if out.len() > cap {
            return Ok(());
        }
    }
    Ok(())
}

fn series_key_from_path(root: &Path, path: &Path) -> Option<SeriesKey> {
    let relative = path.strip_prefix(root.join("candle-store")).ok()?;
    let parts = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let symbol = path.file_stem()?.to_string_lossy().into_owned();
    let make =
        |asset: &str, market: &str, venue: &str, timeframe: &str, request_market: &str| SeriesKey {
            asset: asset.into(),
            market: market.into(),
            venue: venue.into(),
            symbol: symbol.clone(),
            timeframe: timeframe.into(),
            request_market: request_market.into(),
        };
    match parts.as_slice() {
        [venue, timeframe, _] if matches!(venue.as_str(), "krx" | "nxt") => {
            Some(make("equity_kr", "kr", venue, timeframe, venue))
        }
        [venue, timeframe, _] if venue == "unified" && matches!(timeframe.as_str(), "W" | "M" | "Y") => {
            Some(make("equity_kr", "kr", venue, timeframe, venue))
        }
        [market, timeframe, _] if market == "us" && timeframe != "by-id" => {
            Some(make("equity_us", "us", "regular", timeframe, market))
        }
        [market, family, timeframe, _]
            if market == "us"
                && family == "by-id"
                && crate::us_ticker_identity::coords::valid_period(timeframe) =>
        {
            // The stem must be a v1 security key; a stray legacy-shaped name
            // under by-id is not a series the ledger will adopt. The period is
            // validated exactly like the coordinate parser.
            symbol
                .parse::<crate::us_ticker_identity::UsSecurityKey>()
                .ok()?;
            Some(make("equity_us", "us", "regular", timeframe, market))
        }
        [family, market, timeframe, _] if family == "index" && market == "krx" => {
            Some(make("index_kr", "kr", "krx", timeframe, market))
        }
        [family, market, timeframe, _] if family == "index" && market == "us" => {
            Some(make("index_us", "us", "regular", timeframe, market))
        }
        [family, market, timeframe, _] if family == "derivatives" && market == "krx" => {
            Some(make("derivative_kr", "kr", "krx", timeframe, market))
        }
        [family, market, timeframe, _] if family == "derivatives" => Some(make(
            "derivative_overseas",
            market,
            market,
            timeframe,
            market,
        )),
        [family, asset, market, timeframe, _] if family == "bonds" => Some(make(
            asset,
            if market == "krx" { "kr" } else { market },
            market,
            timeframe,
            market,
        )),
        _ => None,
    }
}

/// M2 shares the existing identity parser; it owns no second market/path table.
pub(crate) fn series_identity_for_store_ref(
    store_ref: &str,
) -> Option<crate::series_ledger_store::format::Identity> {
    let key = series_key_from_path(Path::new(""), Path::new(store_ref))?;
    Some(crate::series_ledger_store::format::Identity {
        asset: key.asset,
        market: key.market,
        venue: key.venue,
        symbol: key.symbol,
        timeframe: key.timeframe,
    })
}

fn scan_series_file(
    file: &SeriesFile,
    window_start: NaiveDate,
    total_bytes: &mut u64,
    lease: &crate::series_ledger_store::ExclusiveLease,
) -> Result<SeriesScan> {
    if !crate::candle_wal::readable_under_exclusive(&file.path, lease) {
        return Ok(SeriesScan::default());
    }
    let metadata = fs::metadata(&file.path)?;
    if metadata.len() == 0 {
        return Ok(SeriesScan::default());
    }
    let first_line = read_first_line(&file.path)?;
    *total_bytes = total_bytes.saturating_add(first_line.len() as u64);
    let first_date = parse_series_line(&first_line, &file.key)?.map(|(date, _, _)| date);
    let tail_cap = series_tail_cap(&file.key);
    let (tail, truncated) = read_tail(&file.path, tail_cap)?;
    *total_bytes = total_bytes.saturating_add(tail.len() as u64);
    let mut scan = SeriesScan {
        first_date,
        ..SeriesScan::default()
    };
    let data_root = file
        .path
        .ancestors()
        .find(|p| p.join(&file.store_ref) == file.path)
        .ok_or_else(|| anyhow!("series root missing"))?;
    let wal_committed = crate::candle_wal::is_committed_under_exclusive(
        &data_root.to_string_lossy(),
        &file.store_ref,
        lease,
    )?;
    for line in tail.lines() {
        let Some((date, volume, row_hash)) = parse_series_line(line, &file.key)? else {
            continue;
        };
        scan.last_date = Some(date.clone());
        let date = domestic_periods::date_key(&file.key, &date)?;
        if !domestic_periods::intersects(
            &file.key,
            &date,
            &window_start.format("%Y%m%d").to_string(),
            None,
        )? {
            continue;
        }
        let observed = scan.observed.entry(date).or_default();
        observed.rows += 1;
        if wal_committed && crate::candle_csv::Row::parse(line)?.source != "legacy_unattributed" {
            observed.attributed_rows += 1;
        }
        observed.has_zero_volume |= volume == 0.0;
        observed.row_hashes.push(row_hash);
    }
    let window_start_text = window_start.format("%Y%m%d").to_string();
    let required_start = scan.first_date.as_ref().map_or_else(
        || window_start_text.clone(),
        |first| first.max(&window_start_text).clone(),
    );
    let required_start = domestic_periods::date_key(&file.key, &required_start)?;
    if truncated
        && scan
            .observed
            .keys()
            .next()
            .is_some_and(|date| date > &required_start)
    {
        return Err(anyhow!(
            "per-series tail cap cannot cover reconcile window: {}",
            file.store_ref
        ));
    }
    Ok(scan)
}

fn parse_series_line(line: &str, key: &SeriesKey) -> Result<Option<(String, f64, String)>> {
    if line.trim().is_empty() {
        return Ok(None);
    }
    let values = line.split(',').collect::<Vec<_>>();
    if !matches!(values.len(), 6 | 10) {
        return Err(anyhow!("invalid candle row shape for {}", key.symbol));
    }
    let timestamp = values[0].parse::<i64>()?;
    let open = values[1].parse::<f64>()?;
    let high = values[2].parse::<f64>()?;
    let low = values[3].parse::<f64>()?;
    let close = values[4].parse::<f64>()?;
    let volume = values[5].parse::<f64>()?;
    if ![open, high, low, close].into_iter().all(f64::is_finite)
        || open <= 0.0
        || high <= 0.0
        || low <= 0.0
        || close <= 0.0
        || (volume > 0.0 && (high < open.max(close) || low > open.min(close) || high < low))
    {
        return Err(anyhow!("invalid candle OHLC for {}", key.symbol));
    }
    if !volume.is_finite() || volume < 0.0 {
        return Err(anyhow!("invalid candle volume for {}", key.symbol));
    }
    let utc = DateTime::from_timestamp(timestamp, 0)
        .ok_or_else(|| anyhow!("invalid candle timestamp {timestamp}"))?;
    let date = if matches!(key.timeframe.as_str(), "D" | "W" | "M" | "Y") {
        utc.format("%Y%m%d").to_string()
    } else {
        utc.with_timezone(&series_timezone(key))
            .format("%Y%m%d")
            .to_string()
    };
    let row_hash = if domestic_periods::uses_bucket(key) {
        crate::candle_csv::Row::parse(line)?.row_hash
    } else {
        sha256_hex(line.as_bytes())
    };
    Ok(Some((date, volume, row_hash)))
}

fn series_timezone(key: &SeriesKey) -> Tz {
    match key.market.as_str() {
        "kr" => Seoul,
        "us" => New_York,
        "cme" => Chicago,
        _ => UTC,
    }
}

fn read_first_line(path: &Path) -> Result<String> {
    let mut line = String::new();
    BufReader::new(File::open(path)?).read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn read_tail(path: &Path, cap: u64) -> Result<(String, bool)> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(cap);
    file.seek(SeekFrom::Start(start))?;
    let mut raw = Vec::with_capacity((length - start) as usize);
    file.read_to_end(&mut raw)?;
    if start > 0 {
        if let Some(position) = raw.iter().position(|byte| *byte == b'\n') {
            raw.drain(..=position);
        } else {
            return Err(anyhow!("tail cap is smaller than one candle row"));
        }
    }
    Ok((String::from_utf8(raw)?, start > 0))
}

fn series_tail_cap(key: &SeriesKey) -> u64 {
    if !key.timeframe.ends_with('m') {
        return 128 * 1024;
    }
    match key.venue.as_str() {
        "regular" => 2 * 1024 * 1024,
        "nxt" => 1024 * 1024,
        _ => 512 * 1024,
    }
}

#[derive(Default)]
struct CurrentCatalog {
    kr: HashSet<String>,
    us: HashSet<String>,
}

fn load_current_catalog(root: &Path) -> Result<CurrentCatalog> {
    let mut out = CurrentCatalog::default();
    let kr = fs::read_to_string(root.join("shared/catalog/kr/symbols.json"))?;
    for item in serde_json::from_str::<Vec<serde_json::Value>>(&kr)? {
        if let Some(code) = item.get("code").and_then(|value| value.as_str()) {
            out.kr.insert(code.to_string());
        }
    }
    let us = fs::read_to_string(root.join("shared/catalog/us/symbols.json"))?;
    for item in serde_json::from_str::<Vec<serde_json::Value>>(&us)? {
        if let Some(symbol) = item.get("symbol").and_then(|value| value.as_str()) {
            out.us.insert(symbol.to_string());
        }
    }
    Ok(out)
}

fn catalog_contains(catalog: &CurrentCatalog, key: &SeriesKey) -> bool {
    match (key.asset.as_str(), key.venue.as_str()) {
        ("equity_kr", "krx") => catalog.kr.contains(&key.symbol),
        ("equity_us", "regular") => catalog.us.contains(&key.symbol),
        _ => false,
    }
}

fn eligibility_evidence(
    scan: &SeriesScan,
    current_catalog: bool,
    registered: bool,
    window_start: &str,
    window_end: &str,
) -> EligibilityEvidence {
    let start = scan
        .first_date
        .clone()
        .unwrap_or_else(|| window_end.to_string());
    let eligibility_start = start.max(window_start.to_string());
    let recently_observed = scan
        .last_date
        .as_deref()
        .is_some_and(|date| dates_within_days(date, window_end, 7));
    let open_ended = current_catalog || registered || recently_observed;
    EligibilityEvidence {
        listing_start_date: scan.first_date.clone(),
        listing_start_proof: if scan.first_date.is_some() {
            "first_canonical_store_row".into()
        } else {
            "current_master_presence_start_unknown".into()
        },
        listing_end_date: (!open_ended).then(|| scan.last_date.clone()).flatten(),
        listing_end_proof: if open_ended {
            "no_listing_end_asserted".into()
        } else {
            "not_currently_eligible_last_store_row_bound".into()
        },
        eligibility_start_date: eligibility_start,
        eligibility_start_proof: if current_catalog {
            "current_master_and_listing_start_bound".into()
        } else if registered {
            "durable_ingestion_registration_and_listing_start_bound".into()
        } else {
            "observed_store_range_only".into()
        },
        eligibility_end_date: (!open_ended).then(|| scan.last_date.clone()).flatten(),
        eligibility_end_proof: if current_catalog {
            "current_master_presence".into()
        } else if registered {
            "durable_ingestion_registration".into()
        } else if open_ended {
            "recent_store_observation".into()
        } else {
            "last_store_row_bound".into()
        },
    }
}

fn dates_within_days(left: &str, right: &str, days: i64) -> bool {
    let Ok(left) = NaiveDate::parse_from_str(left, "%Y%m%d") else {
        return false;
    };
    let Ok(right) = NaiveDate::parse_from_str(right, "%Y%m%d") else {
        return false;
    };
    let delta = right.signed_duration_since(left).num_days();
    (0..=days).contains(&delta)
}

fn confirmed_open_dates(
    calendar: &MarketCalendarLedger,
    start: &str,
    end: &str,
) -> HashMap<(String, String), Vec<(String, String)>> {
    let mut out = HashMap::<(String, String), Vec<(String, String)>>::new();
    for entry in &calendar.entries {
        if (entry.state == CalendarState::ConfirmedOpen
            || crate::official_calendar::admitted(entry) && entry.state.is_open())
            && entry.date.as_str() >= start
            && entry.date.as_str() <= end
        {
            out.entry((entry.market.clone(), entry.venue.clone()))
                .or_default()
                .push((entry.date.clone(), entry.proof.proof_id.clone()));
        }
    }
    for dates in out.values_mut() {
        dates.sort();
        dates.dedup();
    }
    out
}

// Legacy series reconciliation only. N2 and product reads MUST use
// market_date_entry, whose NXT path requires independent evidence and cutover.
fn calendar_key(key: &SeriesKey) -> Option<(String, String)> {
    match (key.market.as_str(), key.venue.as_str()) {
        ("kr", "krx" | "nxt") => Some(("kr".into(), "krx".into())),
        ("us", "regular") => Some(("us".into(), "regular".into())),
        _ => None,
    }
}

fn expected_dates_for_series(
    key: &SeriesKey,
    open_dates: &HashMap<(String, String), Vec<(String, String)>>,
    eligibility: &EligibilityEvidence,
    today: NaiveDate,
) -> Result<BTreeSet<String>> {
    let Some(calendar_key) = calendar_key(key) else {
        return Ok(BTreeSet::new());
    };
    let eligible = open_dates
        .get(&calendar_key)
        .into_iter()
        .flatten()
        .map(|(date, _)| date.clone())
        .filter(|date| {
            date >= &eligibility.eligibility_start_date
                && eligibility
                    .eligibility_end_date
                    .as_ref()
                    .is_none_or(|end| date <= end)
        })
        .collect::<Vec<_>>();
    if key.timeframe == "D" || key.timeframe.ends_with('m') {
        return Ok(eligible.into_iter().collect());
    }
    let mut groups = BTreeMap::<String, String>::new();
    for date in eligible {
        let Ok(parsed) = NaiveDate::parse_from_str(&date, "%Y%m%d") else {
            continue;
        };
        let group = match key.timeframe.as_str() {
            "W" => format!(
                "{:04}-{:02}",
                parsed.iso_week().year(),
                parsed.iso_week().week()
            ),
            "M" => format!("{:04}-{:02}", parsed.year(), parsed.month()),
            "Y" => format!("{:04}", parsed.year()),
            _ => continue,
        };
        let complete_group = match key.timeframe.as_str() {
            "W" => parsed.iso_week() != today.iso_week(),
            "M" => (parsed.year(), parsed.month()) != (today.year(), today.month()),
            "Y" => parsed.year() != today.year(),
            _ => false,
        };
        if complete_group {
            groups.insert(group, date);
        }
    }
    Ok(groups.into_values().collect())
}

fn latest_matching_request<'a>(
    requests: &'a [IngestionRequest],
    key: &SeriesKey,
) -> Option<&'a IngestionRequest> {
    requests
        .iter()
        .filter(|request| {
            request.key.asset == key.asset
                && request.key.market == key.request_market
                && (request.key.symbol == key.symbol
                    || key.symbol.ends_with(&format!("@{}", request.key.symbol)))
                && request.key.timeframe == key.timeframe
        })
        .max_by(|left, right| left.updated_at.cmp(&right.updated_at))
}

fn load_retained_proofs(
    root: &Path,
    requests: &[IngestionRequest],
) -> Result<HashMap<String, Vec<RetainedProviderProof>>> {
    let ids = requests
        .iter()
        .map(|request| request.request_id.as_str())
        .collect::<HashSet<_>>();
    let directory = root.join("candle-ingestion/provider-proofs");
    let Ok(iter) = fs::read_dir(&directory) else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::<String, Vec<RetainedProviderProof>>::new();
    for item in iter {
        let path = item?.path();
        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let Some(request_id) = ids
            .iter()
            .find(|request_id| name.starts_with(&format!("{request_id}-")))
        else {
            continue;
        };
        let raw = fs::read_to_string(&path)?;
        let proof = serde_json::from_str::<RetainedProviderProof>(&raw)?;
        if proof.end_proof.is_some() {
            out.entry((*request_id).to_string())
                .or_default()
                .push(proof);
        }
    }
    Ok(out)
}

fn proof_covers(proof: &RetainedProviderProof, date: &str) -> bool {
    let start = normalize_proof_date(&proof.request_date_start);
    let end = normalize_proof_date(&proof.request_date_end);
    !start.is_empty() && !end.is_empty() && date >= start.as_str() && date <= end.as_str()
}

fn normalize_proof_date(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).take(8).collect()
}

fn series_state(
    key: &SeriesKey,
    observed: Option<&ObservedDate>,
    request: Option<&IngestionRequest>,
    _proof: Option<&RetainedProviderProof>,
    daily_zero_proof: bool,
) -> (SeriesDateState, String) {
    if request.is_some_and(|request| {
        request.state == RequestState::Failed
            && request.error.as_ref().is_some_and(|error| !error.resumable)
    }) {
        return (
            SeriesDateState::Terminal,
            "non_resumable_request_failure".into(),
        );
    }
    if observed.is_some_and(|value| value.rows > 0) {
        return (SeriesDateState::Complete, "canonical_rows".into());
    }
    if key.timeframe.ends_with('m') && daily_zero_proof {
        return (SeriesDateState::NoTrade, "no_trade_proved_by_daily".into());
    }
    (
        SeriesDateState::Retry,
        "confirmed_open_without_proved_series_result".into(),
    )
}

fn bounded_next_retry(
    now: DateTime<Utc>,
    attempt: u32,
    request: Option<&IngestionRequest>,
) -> Result<DateTime<Utc>> {
    let base = request
        .and_then(|request| DateTime::parse_from_rfc3339(&request.updated_at).ok())
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or(now);
    let exponent = attempt.min(8);
    let delay_minutes = 5i64.saturating_mul(1i64 << exponent).min(24 * 60);
    Ok((base + chrono::Duration::minutes(delay_minutes)).max(now))
}

fn observed_rows_hash(observed: &ObservedDate) -> String {
    let mut hashes = observed.row_hashes.clone();
    hashes.sort();
    sha256_hex(hashes.join("|").as_bytes())
}

/// #48 C4-b: streaming aggregate of a canonical 6-column CSV using the same
/// `parse_series_line`/`observed_rows_hash` contract as `reconcile`. Callers
/// keep ownership of the file/budget; this helper never reads a CSV itself.
pub(crate) struct SixColumnCsvDates {
    key: SeriesKey,
    observed: BTreeMap<String, ObservedDate>,
}

impl SixColumnCsvDates {
    pub(crate) fn for_store_ref(root: &str, coordinate: &str) -> Result<Self> {
        let path = Path::new(root).join(coordinate);
        let key = series_key_from_path(Path::new(root), &path)
            .ok_or_else(|| anyhow!("unsupported coordinate for CSV aggregation"))?;
        Ok(Self {
            key,
            observed: BTreeMap::new(),
        })
    }

    pub(crate) fn push(&mut self, line: &str) -> Result<()> {
        let Some((date, _volume, row_hash)) = parse_series_line(line, &self.key)? else {
            return Ok(());
        };
        let date = domestic_periods::date_key(&self.key, &date)?;
        let observed = self.observed.entry(date).or_default();
        observed.rows += 1;
        observed.row_hashes.push(row_hash);
        Ok(())
    }

    pub(crate) fn finish(self) -> BTreeMap<String, (usize, String)> {
        self.observed
            .into_iter()
            .map(|(date, observed)| {
                let hash = observed_rows_hash(&observed);
                (date, (observed.rows, hash))
            })
            .collect()
    }
}

fn series_date_identity(key: &SeriesKey, date: &str) -> String {
    // Timeframe is intentionally excluded: a g3204 D row is the independent
    // evidence used to classify a missing g3203 minute series for the same
    // instrument and trading date.
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        key.asset, key.market, key.venue, key.symbol, date
    )
}

fn enforce_reconcile_runtime(
    started: Instant,
    limits: &ReconcileLimits,
    bytes: u64,
    entries: usize,
) -> Result<()> {
    if started.elapsed() > Duration::from_secs(limits.max_wall_seconds) {
        return Err(anyhow!(
            "reconcile wall cap exceeded: {:?} > {}s",
            started.elapsed(),
            limits.max_wall_seconds
        ));
    }
    if bytes > limits.max_bytes {
        return Err(anyhow!("reconcile byte cap exceeded"));
    }
    if entries > limits.max_entries {
        return Err(anyhow!("reconcile entry cap exceeded"));
    }
    Ok(())
}

pub(crate) fn wal_ingestion_key(
    root: &str,
    coordinate: &str,
) -> Result<crate::candle_ingestion::IngestionKey> {
    let key = series_key_from_path(Path::new(root), &Path::new(root).join(coordinate))
        .ok_or_else(|| anyhow!("invalid WAL coordinate"))?;
    Ok(crate::candle_ingestion::IngestionKey {
        asset: key.asset,
        market: key.request_market,
        symbol: key.symbol,
        timeframe: key.timeframe,
        physical_id: None,
        identity_map_revision: None,
    })
}

/// N7-D step 6 projection into the existing N1 schema. Repeated redo replaces
/// dated observations deterministically; it never increments request attempts.
/// The shared lock also covers whole-tree reconciliation so a stale snapshot
/// cannot overwrite a newer WAL projection.
pub(crate) fn apply_wal_rows(
    data_root: &str,
    coordinate: &str,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
    permit: &crate::series_ledger_store::LegacyWritePermit,
) -> Result<()> {
    apply_wal_image(data_root, coordinate, rows, error, permit, false)
}

pub(crate) fn apply_wal_image(
    data_root: &str,
    coordinate: &str,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
    permit: &crate::series_ledger_store::LegacyWritePermit,
    replace_image: bool,
) -> Result<()> {
    permit.check_coordinate(Path::new(data_root), coordinate)?;
    let _writer = SERIES_WRITE_LOCK
        .lock()
        .map_err(|_| anyhow!("series ledger lock poisoned"))?;
    let root = Path::new(data_root);
    let ledger_path = series_ledger_path(root);
    let mut ledger: SeriesDateLedger = match fs::read(&ledger_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SeriesDateLedger {
            schema_version: SERIES_LEDGER_SCHEMA,
            reconciled_at: Utc::now().to_rfc3339(),
            window_start: String::new(),
            window_end: String::new(),
            scan_complete: false,
            stats: SeriesScanStats {
                files_discovered: 0,
                series_scanned: 0,
                bytes_read: 0,
                entries_written: 0,
                limits: ReconcileLimits::from_env(),
            },
            series: Vec::new(),
        },
        Err(e) => return Err(e.into()),
    };
    let existing = ledger
        .series
        .iter()
        .find(|series| series.store_ref == coordinate)
        .cloned();
    let projected = project_wal_image(
        data_root,
        coordinate,
        existing,
        rows,
        error,
        replace_image,
    )?;
    if let Some(series) = ledger
        .series
        .iter_mut()
        .find(|series| series.store_ref == coordinate)
    {
        *series = projected;
    } else {
        ledger.series.push(projected);
    }
    ledger.series.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    write_json_durable(&ledger_path, &ledger)
}

/// §3-2 conflict demotion for existing warning-free series. Completed dates of
/// the named `by-id` coordinates become `Retry` with the `provisional_invalidated`
/// proof/error class. The CSV bytes, observed row counts, proof ids and original
/// proofs are left untouched.
pub(crate) fn demote_provisional_series_dates(
    data_root: &str,
    by_id_coordinates: &[String],
    proof_kind: &str,
) -> Result<usize> {
    if by_id_coordinates.is_empty() {
        return Ok(0);
    }
    let _writer = SERIES_WRITE_LOCK
        .lock()
        .map_err(|_| anyhow!("series ledger lock poisoned"))?;
    let path = series_ledger_path(Path::new(data_root));
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    let mut ledger: SeriesDateLedger = serde_json::from_slice(&bytes)?;
    let targets: std::collections::HashSet<&str> =
        by_id_coordinates.iter().map(String::as_str).collect();
    let mut demoted = 0;
    for series in &mut ledger.series {
        if !targets.contains(series.store_ref.as_str()) {
            continue;
        }
        for date in &mut series.dates {
            if date.state == SeriesDateState::Complete {
                date.state = SeriesDateState::Retry;
                date.proof_kind = proof_kind.to_string();
                date.last_error_class = Some(proof_kind.to_string());
                demoted += 1;
            }
        }
    }
    if demoted > 0 {
        write_json_durable(&path, &ledger)?;
    }
    Ok(demoted)
}

/// U30 retires observations and their old date slots, preserving shared calendar
/// and eligibility evidence. The next reconciliation builds fresh bucket slots.
pub(crate) fn reset_period_coordinate(
    root: &str,
    coordinate: &str,
    permit: &crate::series_ledger_store::LegacyWritePermit,
) -> Result<()> {
    crate::candle_store::period_reset::validate_settlement_coordinate(coordinate)?;
    permit.check_coordinate(Path::new(root), coordinate)?;
    let _writer = SERIES_WRITE_LOCK.lock().map_err(|_| anyhow!("series ledger lock poisoned"))?;
    let path = series_ledger_path(Path::new(root));
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut ledger: SeriesDateLedger = serde_json::from_slice(&bytes)?;
    if let Some(series) = ledger.series.iter_mut().find(|s| s.store_ref == coordinate) {
        series.dates.clear();
    }
    ledger.stats.entries_written = ledger.series.iter().map(|s| s.dates.len()).sum();
    write_json_durable(&path, &ledger)
}

/// Pure one-coordinate projection shared by the legacy and physical-v2 writers.
/// It does not acquire a generation/CSV lock and never reads or sorts the whole
/// series ledger. Callers own admission and durable publication.
pub(crate) fn project_wal_coordinate(
    data_root: &str,
    coordinate: &str,
    existing: Option<SeriesLedgerSeries>,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
) -> Result<SeriesLedgerSeries> {
    project_wal_image(data_root, coordinate, existing, rows, error, false)
}

// Cached calendar replay for schedule diagnostics and legacy migration tools.
pub(crate) fn cached_market_calendar(data_root: &str) -> Result<Arc<MarketCalendarLedger>> {
    let path = market_ledger_path(Path::new(data_root));
    replay_cache::load(data_root).with_context(|| {
        format!(
            "market calendar required for WAL projection: {}",
            path.display()
        )
    })
}

// Bulk M2 callers project hundreds of coordinates against one quiesced
// calendar. Reloading the market ledger and its raw replay per coordinate made
// verify exceed its 600 s deadline; the result is identical to the per-call load.
#[cfg(test)]
pub(crate) fn project_wal_coordinate_with_calendar(
    data_root: &str,
    coordinate: &str,
    existing: Option<SeriesLedgerSeries>,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
    calendar: &MarketCalendarLedger,
) -> Result<SeriesLedgerSeries> {
    project_wal_image_with_calendar(
        data_root, coordinate, existing, rows, error, calendar, false,
    )
}

pub(crate) fn project_wal_image_with_calendar(
    data_root: &str,
    coordinate: &str,
    existing: Option<SeriesLedgerSeries>,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
    _calendar: &MarketCalendarLedger,
    replace_image: bool,
) -> Result<SeriesLedgerSeries> {
    project_wal_image(data_root, coordinate, existing, rows, error, replace_image)
}

pub(crate) fn project_wal_image(
    data_root: &str,
    coordinate: &str,
    existing: Option<SeriesLedgerSeries>,
    rows: &[crate::candle_csv::Row],
    error: Option<&str>,
    replace_image: bool,
) -> Result<SeriesLedgerSeries> {
    let _measurement = crate::boot_recovery_metrics::Validation::start();
    let summary = summarize_wal_rows(data_root, coordinate, &mut crate::candle_authority::Rows::Slice(rows))?;
    project_wal_summary(data_root, coordinate, existing, &summary, error, replace_image)
}

pub(crate) fn summarize_wal_rows(data_root: &str, coordinate: &str, source: &mut crate::candle_authority::Rows<'_>) -> Result<crate::candle_authority::projection::Summary> {
    let root = Path::new(data_root);
    let key = series_key_from_path(root, &root.join(coordinate)).ok_or_else(|| anyhow!("unrecognized WAL series {coordinate}"))?;
    let uses_bucket = domestic_periods::uses_bucket(&key);
    let is_daily_or_above = matches!(key.timeframe.as_str(), "D" | "W" | "M" | "Y");
    let tz = series_timezone(&key);
    crate::candle_authority::projection::summarize(data_root, source, |row| {
        let utc = DateTime::from_timestamp(row.candle.ts, 0).ok_or_else(|| anyhow!("invalid WAL timestamp"))?;
        let date = if is_daily_or_above { utc.format("%Y%m%d").to_string() }
            else { utc.with_timezone(&tz).format("%Y%m%d").to_string() };
        if uses_bucket { domestic_periods::date_key(&key, &date) } else { Ok(date) }
    })
}

#[cfg(test)]
pub(crate) fn project_wal_summary_with_calendar(
    data_root: &str, coordinate: &str, existing: Option<SeriesLedgerSeries>,
    summary: &crate::candle_authority::projection::Summary, error: Option<&str>,
    _calendar: &MarketCalendarLedger, replace_image: bool,
) -> Result<SeriesLedgerSeries> {
    project_wal_summary(data_root, coordinate, existing, summary, error, replace_image)
}

pub(crate) fn project_wal_summary(
    data_root: &str, coordinate: &str, existing: Option<SeriesLedgerSeries>,
    summary: &crate::candle_authority::projection::Summary, error: Option<&str>,
    replace_image: bool,
) -> Result<SeriesLedgerSeries> {
    let root = Path::new(data_root);
    let path = root.join(coordinate);
    let Some(key) = series_key_from_path(root, &path) else {
        return Err(anyhow!("unrecognized WAL series {coordinate}"));
    };
    let mut series = existing.unwrap_or_else(|| SeriesLedgerSeries {
        asset: key.asset.clone(),
        market: key.market.clone(),
        venue: key.venue.clone(),
        symbol: key.symbol.clone(),
        timeframe: key.timeframe.clone(),
        store_ref: coordinate.into(),
        dates: Vec::new(),
        eligibility: EligibilityEvidence {
            listing_start_date: None,
            listing_start_proof: String::new(),
            listing_end_date: None,
            listing_end_proof: String::new(),
            eligibility_start_date: String::new(),
            eligibility_start_proof: String::new(),
            eligibility_end_date: None,
            eligibility_end_proof: String::new(),
        },
    });
    if series.store_ref != coordinate
        || series.asset != key.asset
        || series.market != key.market
        || series.venue != key.venue
        || series.symbol != key.symbol
        || series.timeframe != key.timeframe
    {
        return Err(anyhow!("WAL coordinate identity mismatch"));
    }
    if let Some(error) = error {
        for date in &mut series.dates {
            date.state = SeriesDateState::Retry;
            date.last_error_class = Some(error.into());
            date.proof_kind = error.into();
        }
    }
    if domestic_periods::uses_bucket(&key) {
        let mut normalized = BTreeMap::<String, SeriesDateEntry>::new();
        for mut entry in std::mem::take(&mut series.dates) {
            let date = domestic_periods::date_key(&key, &entry.trading_date)?;
            // Old physical slots are not evidence for the new logical hash.
            // The canonical image below rebuilds observations on every replay.
            entry.trading_date = date.clone();
            // Remember retired observations before clearing physical-slot evidence.
            // A bucket present in the replacement image gets a fresh entry below.
            let removed = replace_image && error.is_none() && entry.observed_rows > 0;
            if removed {
                entry.proof_kind = "wal_replace_observation_removed".into();
            }
            entry.observed_rows = 0;
            entry.observed_rows_hash.clear();
            entry.state = SeriesDateState::Retry;
            entry.proof_id.clear();
            normalized
                .entry(date)
                .and_modify(|slot| {
                    if removed {
                        slot.proof_kind = entry.proof_kind.clone();
                    }
                })
                .or_insert(entry);
        }
        series.dates = normalized.into_values().collect();
    }
    let dates = &summary.dates;
    let identity_map = match crate::us_ticker_identity::coords::parse_us_coordinate(coordinate) {
        Some(crate::us_ticker_identity::ParsedUsCoordinate::ById { .. }) => {
            Some(crate::us_ticker_identity::IdentityMapStore::new(
                &crate::us_ticker_identity::coords::identity_dir(data_root),
            )
            .load()?)
        }
        _ => None,
    };
    let mut retain_error = None;
    series.dates.retain(|entry| {
        match crate::us_ticker_identity::retain_projected_date_with(
            identity_map.as_ref(),
            coordinate,
            &entry.trading_date,
            dates.contains_key(&entry.trading_date),
            entry.observed_rows,
        ) {
            Ok(keep) => keep,
            Err(error) => {
                retain_error = Some(error);
                false
            }
        }
    });
    if let Some(error) = retain_error {
        return Err(error);
    }
    // Only full-image domestic replacement retires observations. Preserve the
    // date slot and its expected/calendar/retry evidence; it is no longer Complete.
    if replace_image && error.is_none() && matches!(key.venue.as_str(), "krx" | "nxt" | "unified") {
        for entry in &mut series.dates {
            if !dates.contains_key(&entry.trading_date) && entry.observed_rows > 0 {
                entry.observed_rows = 0;
                entry.observed_rows_hash.clear();
                entry.proof_id.clear();
                entry.proof_kind = "wal_replace_observation_removed".into();
                if matches!(
                    entry.state,
                    SeriesDateState::Complete | SeriesDateState::Partial
                ) {
                    entry.state = SeriesDateState::Retry;
                }
            }
        }
    }
    let mut slots: Vec<Option<SeriesDateEntry>> = std::mem::take(&mut series.dates)
        .into_iter()
        .map(Some)
        .collect();
    let mut index: HashMap<String, usize> = HashMap::with_capacity(slots.len());
    for (position, slot) in slots.iter().enumerate() {
        if let Some(entry) = slot {
            index.entry(entry.trading_date.clone()).or_insert(position);
        }
    }
    for (date, observed) in dates {
        let existing = index.get(date).and_then(|&position| slots[position].take());
        let (provider_bad_rows, expected, attempt_count, next_retry_at, request_hash, calendar_proof_id) =
            match existing {
                Some(existing) => (
                    existing.provider_bad_rows,
                    existing.expected,
                    existing.attempt_count,
                    existing.next_retry_at,
                    existing.request_hash,
                    existing.calendar_proof_id,
                ),
                None => (Vec::new(), false, 0, None, String::new(), String::new()),
            };
        let entry = SeriesDateEntry {
            provider_bad_rows,
            trading_date: date.clone(),
            state: if error.is_some() {
                SeriesDateState::Retry
            } else {
                SeriesDateState::Complete
            },
            expected,
            attempt_count,
            next_retry_at,
            last_error_class: error.map(str::to_string),
            proof_id: observed.proof.clone(),
            request_hash,
            calendar_proof_id,
            observed_rows: observed.count,
            observed_rows_hash: observed.hashes.clone(),
            proof_kind: error.unwrap_or("wal_commit").into(),
        };
        match index.get(date).copied() {
            Some(position) => slots[position] = Some(entry),
            None => {
                let position = slots.len();
                index.insert(date.clone(), position);
                slots.push(Some(entry));
            }
        }
    }
    series.dates = slots.into_iter().flatten().collect();
    series
        .dates
        .sort_by(|a, b| a.trading_date.cmp(&b.trading_date));
    Ok(series)
}

fn market_ledger_path(root: &Path) -> PathBuf {
    root.join("shared/market-calendar/market-ledger.json")
}

fn series_ledger_path(root: &Path) -> PathBuf {
    root.join("candle-ingestion/series-date-ledger.json")
}

/// Test-only accessor so fixtures can snapshot the ledger without repeating its
/// repository path literal (the M2 ownership scanner forbids new literals).
#[cfg(test)]
pub(crate) fn series_ledger_path_for_test(data_root: &str) -> PathBuf {
    series_ledger_path(Path::new(data_root))
}

fn record_reconcile_failure(data_root: &str, stage: &str, error: &anyhow::Error) -> Result<()> {
    let failure = ReconcileFailure {
        schema_version: 1,
        stage: stage.to_string(),
        error_class: if error.to_string().contains("cap") {
            "reconcile_cap".into()
        } else {
            "reconcile_failed".into()
        },
        failed_at: Utc::now().to_rfc3339(),
        last_good_retained: true,
        message: sanitize_error(&format!("{error:#}")),
    };
    write_json_durable(
        &Path::new(data_root)
            .join("shared/data-integrity/reconcile-failures")
            .join(format!("{stage}-latest.json")),
        &failure,
    )
}

fn sanitize_error(error: &str) -> String {
    let compact = error.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = compact.to_ascii_lowercase();
    let mut cut = compact.len();
    for marker in [
        "authorization",
        "access_token",
        "appsecret",
        "bearer ",
        "client_secret",
    ] {
        if let Some(index) = lower.find(marker) {
            cut = cut.min(index);
        }
    }
    compact[..cut].chars().take(500).collect()
}

struct DurableReplace {
    destination: PathBuf,
    temporary: PathBuf,
    file: Option<File>,
}

impl DurableReplace {
    fn new(path: &Path) -> Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| anyhow!("ledger path has no parent"))?;
        fs::create_dir_all(parent)?;
        let temporary = parent.join(format!(
            ".{}.{}.{}.tmp",
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("ledger"),
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o640);
        }
        let file = options.open(&temporary)?;
        Ok(Self {
            destination: path.to_owned(),
            temporary,
            file: Some(file),
        })
    }

    fn commit(mut self) -> Result<()> {
        let mut file = self
            .file
            .take()
            .ok_or_else(|| anyhow!("durable replacement already closed"))?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&self.temporary, &self.destination)?;
        File::open(
            self.destination
                .parent()
                .ok_or_else(|| anyhow!("ledger path has no parent"))?,
        )?
        .sync_all()?;
        self.temporary = PathBuf::new();
        Ok(())
    }
}

impl Write for DurableReplace {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.file
            .as_mut()
            .expect("durable replacement file open")
            .write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file
            .as_mut()
            .expect("durable replacement file open")
            .flush()
    }
}

impl Drop for DurableReplace {
    fn drop(&mut self) {
        if !self.temporary.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.temporary);
        }
    }
}

pub(crate) fn write_json_durable(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut replacement = DurableReplace::new(path)?;
    serde_json::to_writer_pretty(&mut replacement, value)?;
    replacement.write_all(b"\n")?;
    replacement.commit()
}

fn valid_yyyymmdd(value: &str) -> bool {
    value.len() == 8 && NaiveDate::parse_from_str(value, "%Y%m%d").is_ok()
}

fn sha256_hex(raw: &[u8]) -> String {
    hex::encode(Sha256::digest(raw))
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_ingestion::{Checkpoint, IngestionKey};
    use chrono::TimeZone;

    pub(super) fn temp_root(name: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("mtd-n1-ledger-{name}"))
    }

    fn day_ts(date: &str) -> i64 {
        NaiveDate::parse_from_str(date, "%Y%m%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    fn candle_line(date: &str, volume: f64) -> String {
        format!("{},10,11,9,10,{volume}\n", day_ts(date))
    }

    #[test]
    fn calendar_seed_revision_changes_when_index_csv_changes() {
        let root = temp_root("seed-revision");
        let before = calendar_seed_revision(&root).unwrap();
        assert_eq!(before.len(), 6);
        let path = root.join("candle-store/index/krx/D/101.csv");
        write(&path, &candle_line("20260903", 1.0));
        let after = calendar_seed_revision(&root).unwrap();
        assert_ne!(before, after);
        assert_eq!(after, calendar_seed_revision(&root).unwrap());
        std::fs::remove_file(path).unwrap();
        assert_eq!(before, calendar_seed_revision(&root).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn calendar_revision_written_during_reconcile_wakes_next_poll() {
        let root = temp_root("seed-revision-during-reconcile");
        let path = root.join("candle-store/index/krx/D/101.csv");
        let written = path.clone();
        let (captured, result) = reconcile_calendar_poll_once(&root, move || {
            write(&written, &candle_line("20260903", 1.0));
        })
        .await;
        result.unwrap();
        assert_ne!(captured, calendar_seed_revision(&root));
        let next = calendar_seed_revision(&root);
        assert_eq!(next, calendar_seed_revision(&root));
        let _ = std::fs::remove_dir_all(root);
    }

    pub(super) fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn assert_last_good_and_no_replacement(root: &Path, expected: &[u8]) {
        let ledger = series_ledger_path(root);
        assert_eq!(fs::read(&ledger).unwrap(), expected);
        let prefix = format!(
            ".{}.",
            ledger.file_name().and_then(|value| value.to_str()).unwrap()
        );
        let leftovers = fs::read_dir(ledger.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(&prefix) && name.ends_with(".tmp"))
            .collect::<Vec<_>>();
        assert!(
            leftovers.is_empty(),
            "failed reconcile left replacement files: {leftovers:?}"
        );
    }

    fn write_catalogs(root: &Path) {
        write(
            &root.join("shared/catalog/kr/symbols.json"),
            r#"[{"code":"005930"}]"#,
        );
        write(
            &root.join("shared/catalog/us/symbols.json"),
            r#"[{"symbol":"AAPL"}]"#,
        );
    }

    fn seed_index_files(root: &Path) {
        for symbol in ["001", "101", "301"] {
            write(
                &root.join(format!("candle-store/index/krx/D/{symbol}.csv")),
                &format!(
                    "{}{}",
                    candle_line("20260902", 1.0),
                    candle_line("20260903", 1.0)
                ),
            );
        }
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            write(
                &root.join(format!("candle-store/index/us/D/{symbol}.csv")),
                &candle_line("20260902", 1.0),
            );
        }
    }

    #[test]
    fn n1_dual_reader_sparse_writer_caps_and_exact_axis() {
        let root = temp_root("n1-dual");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let mut entries: Vec<MarketCalendarEntry> = serde_json::from_str(include_str!(
            "../../contracts/fixtures/nxt-calendar/boundary-fixtures.json"
        ))
        .unwrap();
        let b = entries[0].boundary_overrides.clone();
        entries[0].boundary_overrides = None;
        let normal = MarketCalendarLedger {
            schema_version: 1,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries: vec![entries[0].clone()],
        };
        let bytes = serde_json::to_vec(&normal).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("boundary_overrides"));
        let mut value = serde_json::to_value(&normal).unwrap();
        // Compare old v1 field set byte-for-byte; no null-field growth.
        let entry = value["entries"][0].as_object_mut().unwrap();
        entry.remove("boundary_overrides");
        let roundtrip: MarketCalendarLedger = serde_json::from_value(value).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&roundtrip).unwrap());
        for version in [1, 2] {
            let mut ledger = normal.clone();
            ledger.schema_version = version;
            write_json_durable(&market_ledger_path(&root), &ledger).unwrap();
            assert_eq!(
                load_market_calendar(&root.to_string_lossy())
                    .unwrap()
                    .schema_version,
                version
            );
        }
        let mut exception = normal.clone();
        exception.entries[0].boundary_overrides = b;
        write_market_ledger(&root, &exception, 1_000_000, 10).unwrap();
        let output = fs::read(market_ledger_path(&root)).unwrap();
        assert!(!String::from_utf8_lossy(&output).contains("boundary_overrides"));
        assert!(write_market_ledger(&root, &normal, 1, 10).is_err());
        assert!(write_market_ledger(&root, &normal, 1_000_000, 0).is_err());
        assert_eq!(fs::read(market_ledger_path(&root)).unwrap(), output);
        assert_eq!(
            market_date_entry(&root.to_string_lossy(), "kr", "nxt", "20250304")
                .unwrap_err()
                .to_string(),
            "nxt_calendar_unready"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_open_dates_do_not_invent_boundary_history() {
        let root = temp_root("boundary-history");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        for (market, venue) in [("kr", "krx"), ("us", "regular")] {
            assert_eq!(
                market_date_entry(&root.to_string_lossy(), market, venue, "20260902")
                    .unwrap()
                    .state,
                CalendarState::ConfirmedOpen
            );
            assert_eq!(
                market_boundary_entry(&root.to_string_lossy(), market, venue, "20260902")
                    .unwrap_err()
                    .to_string(),
                "boundary_history_unverified"
            );
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nxt_raw_walk_projection_rejects_absence_and_retains_last_good() {
        let root = temp_root("nxt-walk");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        let fixtures = calendar_contract::contract_dir().join("fixtures/nxt-calendar");
        let archive = root.join("nxt-archiver");
        let mut walks = Vec::new();
        for directory in ["calendar-raw", "calendar-proofs"] {
            fs::create_dir_all(archive.join(directory)).unwrap();
            for file in fs::read_dir(fixtures.join(directory)).unwrap() {
                let path = file.unwrap().path();
                fs::copy(
                    &path,
                    archive.join(directory).join(path.file_name().unwrap()),
                )
                .unwrap();
                if directory == "calendar-proofs" {
                    walks.push(path.file_stem().unwrap().to_str().unwrap().to_owned());
                }
            }
        }
        let entries: serde_json::Value =
            serde_json::from_slice(&fs::read(fixtures.join("boundary-fixtures.json")).unwrap())
                .unwrap();
        let mut candidate =
            serde_json::json!({"schema_version":2,"walk_ids":walks,"entries":entries});
        write_json_durable(&archive.join("calendar-candidate.json"), &candidate).unwrap();
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        assert_eq!(
            ledger
                .entries
                .iter()
                .filter(|e| e.venue == "nxt" && e.proof.kind != weekend_rules::KIND)
                .count(),
            3
        );
        for e in ledger
            .entries
            .iter()
            .filter(|e| e.venue == "nxt" && e.proof.kind == weekend_rules::KIND)
        {
            assert_eq!(e.state, CalendarState::ConfirmedClosed);
            assert!(weekend_rules::restore(e).is_ok());
        }
        let last_good = fs::read(market_ledger_path(&root)).unwrap();
        candidate["entries"][0]["state"] = serde_json::json!("confirmed_closed");
        candidate["entries"][0]["proof"]["kind"] = serde_json::json!("nxt_absence_unverified");
        write_json_durable(&archive.join("calendar-candidate.json"), &candidate).unwrap();
        assert!(reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).is_err());
        assert_eq!(fs::read(market_ledger_path(&root)).unwrap(), last_good);
        let _ = fs::remove_dir_all(root);
    }

    // Real LS wire evidence for legacy cache tests; counters alone are not proof.
    fn ls_zero_record(root: &Path, date: &str) -> ProviderCalendarRecord {
        let raw = r#"{"rsp_cd":"00000","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[]}"#;
        let response_hash = sha256_hex(raw.as_bytes());
        let request = BTreeMap::from([("sdate".into(), date.into()), ("edate".into(), date.into())]);
        let record = ProviderCalendarRecord {
            schema_version: 1,
            provider: "ls".into(), market: "us".into(), venue: "regular".into(), date: date.into(),
            endpoint: "/overseas-stock/chart".into(), tr: "g3204".into(), tr_cont: "N".into(),
            http_status: 200, schema_ok: true, completed: true, end_proof: "tr_cont_n".into(),
            request_hash: sha256_hex(&serde_json::to_vec(&request).unwrap()), request,
            raw_response_ref: format!("shared/market-calendar/provider-raw/{response_hash}.json"),
            response_hash,
            ..Default::default()
        };
        write(&root.join(&record.raw_response_ref), raw);
        record
    }

    #[test]
    fn market_ledger_uses_opnd_yn_and_requires_completed_ls_zero_proof() {
        let root = temp_root("market");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        let provider_root = root.join("shared/market-calendar/provider-cache");
        cal0f_tests::write_record(&root, "20260904", "N");
        let zero = ls_zero_record(&root, "20260903");
        write_json_durable(&provider_root.join("ls-us/20260903.json"), &zero).unwrap();
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        let state = |market: &str, venue: &str, date: &str| {
            ledger
                .entries
                .iter()
                .find(|entry| entry.market == market && entry.venue == venue && entry.date == date)
                .map(|entry| entry.state)
                .unwrap()
        };
        assert_eq!(
            state("kr", "krx", "20260904"),
            CalendarState::ConfirmedClosed
        );
        assert_eq!(
            state("us", "regular", "20260903"),
            CalendarState::ConfirmedClosed
        );

        for (schema_ok, completed) in [(true, false), (false, true)] {
            let mut invalid = zero.clone();
            invalid.schema_ok = schema_ok;
            invalid.completed = completed;
            write_json_durable(&provider_root.join("ls-us/20260903.json"), &invalid).unwrap();
            let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
            assert_eq!(
                ledger.entries.iter().find(|e| e.market == "us" && e.date == "20260903").unwrap().state,
                CalendarState::Unverified
            );
        }
        write_json_durable(&provider_root.join("ls-us/20260903.json"), &zero).unwrap();

        let positive = serde_json::json!({
            "schema_version":1,"provider":"kis","date":"20260903","schema_ok":true,
            "completed":false,"exact_positive_rows":1,"request_hash":"positive-q",
            "response_hash":"positive-r","error_class":"incomplete_continuation"
        });
        write_json_durable(&provider_root.join("kis-us/20260903.json"), &positive).unwrap();
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        assert_eq!(
            ledger
                .entries
                .iter()
                .find(|entry| entry.market == "us" && entry.date == "20260903")
                .unwrap()
                .state,
            CalendarState::ConfirmedOpen,
            "a schema-valid positive exact-date row wins even when completion is partial"
        );

        let incomplete_kr = serde_json::json!({
            "schema_version":1,"provider":"kis","date":"20260904","schema_ok":false,
            "completed":false,"error_class":"incomplete_continuation",
            "days":[{"date":"20260904","opnd_yn":"Y"}]
        });
        write_json_durable(&provider_root.join("kis-kr/20260904.json"), &incomplete_kr).unwrap();
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        assert_eq!(
            ledger
                .entries
                .iter()
                .find(|entry| entry.market == "kr" && entry.date == "20260904")
                .unwrap()
                .state,
            CalendarState::Unverified
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cal0e_us_attempt_history_is_ignored_and_state_moves_only_with_new_evidence() {
        // CAL-0e: the gateway keeps every re-query attempt under
        // provider-cache/<provider>/attempts/<date>/ and replaces only the
        // <date>.json pointer. Reconcile must read the pointer alone, stay
        // stable without new evidence, and move only when the pointer changes.
        let root = temp_root("cal0e-us-history");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        let provider_root = root.join("shared/market-calendar/provider-cache");
        let zero = |provider: &str, tag: &str| {
            serde_json::json!({
                "schema_version":2,"provider":provider,"date":"20260924","schema_ok":true,
                "completed":true,"end_proof":"terminal","exact_positive_rows":0,
                "request_hash":format!("{provider}-{tag}-q"),"response_hash":format!("{provider}-{tag}-r")
            })
        };
        let positive = |provider: &str, tag: &str| {
            serde_json::json!({
                "schema_version":2,"provider":provider,"date":"20260924","schema_ok":true,
                "completed":true,"end_proof":"terminal","exact_positive_rows":1,
                "request_hash":format!("{provider}-{tag}-q"),"response_hash":format!("{provider}-{tag}-r")
            })
        };
        let failed = serde_json::json!({
            "schema_version":2,"provider":"ls","date":"20260924","schema_ok":false,
            "completed":false,"error_class":"provider_or_transport",
            "request_hash":"ls-a1-q","response_hash":"ls-a1-r"
        });
        write_json_durable(
            &provider_root.join("kis-us/20260924.json"),
            &zero("kis", "a1"),
        )
        .unwrap();
        write_json_durable(&provider_root.join("ls-us/20260924.json"), &failed).unwrap();
        let history = provider_root.join("kis-us/attempts/20260924");
        write_json_durable(&history.join("01.json"), &zero("kis", "a1")).unwrap();
        write_json_durable(&history.join("02.json"), &positive("kis", "a2")).unwrap();
        write_json_durable(
            &history.join("02.claim.json"),
            &serde_json::json!({"schema_version":1,"provider":"kis-us","date":"20260924","attempt":2}),
        )
        .unwrap();
        write(&history.join("unparseable.json"), "{not json");
        let entry = |ledger: &MarketCalendarLedger| {
            ledger
                .entries
                .iter()
                .find(|entry| entry.market == "us" && entry.date == "20260924")
                .cloned()
                .unwrap()
        };
        let first = entry(&reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap());
        assert_eq!(first.state, CalendarState::Unverified);
        assert_eq!(
            first.proof.provider_record_refs,
            vec![
                "shared/market-calendar/provider-cache/kis-us/20260924.json".to_string(),
                "shared/market-calendar/provider-cache/ls-us/20260924.json".to_string(),
            ],
            "history files must never become ledger evidence"
        );
        let again = entry(&reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap());
        assert_eq!(again.state, first.state);
        assert_eq!(
            again.proof.proof_id, first.proof.proof_id,
            "no new evidence, no change"
        );

        write_json_durable(
            &provider_root.join("kis-us/20260924.json"),
            &positive("kis", "a2"),
        )
        .unwrap();
        let open = entry(&reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap());
        assert_eq!(open.state, CalendarState::ConfirmedOpen);
        assert_ne!(open.proof.proof_id, first.proof.proof_id);

        write_json_durable(
            &provider_root.join("kis-us/20260924.json"),
            &zero("kis", "a3"),
        )
        .unwrap();
        write_json_durable(
            &provider_root.join("ls-us/20260924.json"),
            &ls_zero_record(&root, "20260924"),
        )
        .unwrap();
        let closed =
            entry(&reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap());
        assert_eq!(closed.state, CalendarState::ConfirmedClosed);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn p8_us_calendar_catchup_writer_reconciles_through_core() {
        // Produced by the real Go CollectDue writer with account-free mock transport.
        let raw = fs::read(
            calendar_contract::contract_dir()
                .join("fixtures/market-calendar/p8-us-calendar-catchup.json"),
        )
        .unwrap();
        let fixture: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let root = temp_root("p8-us-calendar-catchup");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        for (path, body) in fixture["files"].as_object().unwrap() {
            write(&root.join(path), body.as_str().unwrap());
        }
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-14T02:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), now).unwrap();
        let dates = fixture["dates"].as_array().unwrap();
        assert_eq!(dates.len(), 7);
        for date in dates {
            let date = date.as_str().unwrap();
            let entry = ledger
                .entries
                .iter()
                .find(|entry| {
                    entry.market == "us" && entry.venue == "regular" && entry.date == date
                })
                .unwrap();
            assert_eq!(entry.state, CalendarState::ConfirmedOpen, "{date}");
            assert_eq!(entry.basis, "confirmed", "{date}");
            assert!(!entry.proof.proof_id.is_empty(), "{date}");
            assert_eq!(entry.source, "kis-or-ls:exact-date-positive", "{date}");
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cal0e_gateway_round_fixture_reconciles_through_core() {
        // CAL-0e fix 1: the gateway test writes these provider-cache bytes
        // through its real re-query writer (including both crash boundaries);
        // core reconcile must publish the same state from them.
        let raw = fs::read(
            calendar_contract::contract_dir()
                .join("fixtures/market-calendar/cal0e-requery-rounds.json"),
        )
        .unwrap();
        let fixture: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 6);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let date = case["date"].as_str().unwrap();
            let root = temp_root(&format!("cal0e-fixture-{name}"));
            let _ledger_owner = crate::series_ledger_store::test_owner(&root);
            seed_index_files(&root);
            for (path, body) in case["files"].as_object().unwrap() {
                write(&root.join(path), body.as_str().unwrap());
            }
            let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
            let entry = ledger
                .entries
                .iter()
                .find(|entry| {
                    entry.market == "us" && entry.venue == "regular" && entry.date == date
                })
                .unwrap();
            let expected = match case["expected_state"].as_str().unwrap() {
                "confirmed_open" => CalendarState::ConfirmedOpen,
                "confirmed_closed" => CalendarState::ConfirmedClosed,
                "unverified" => CalendarState::Unverified,
                other => panic!("unknown expected state {other}"),
            };
            assert_eq!(entry.state, expected, "case {name}");
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn series_reconcile_separates_received_rows_retry_and_daily_no_trade() {
        for (market,venue,symbol) in [("us","regular","AAPL"),("kr","krx","005930")] {
        let axis = if market == "us" { "us" } else { "krx" };
        let coordinate = format!("candle-store/{axis}/D/{symbol}.csv");
        let minute_coordinate = format!("candle-store/{axis}/1m/{symbol}.csv");
        let root = temp_root(&format!("series-{market}"));
        // P8-ZEROVOL-ACCEPT: the store recheck uses the same V0/V1 counterexamples.
        let zero_key = series_key_from_path(
            &root,
            &root.join("candle-store/krx/D/0000Y0.csv"),
        )
        .unwrap();
        let ts = day_ts("20261016");
        let zero_line = format!("{ts},102235,102235,102235,102250,0");
        assert_eq!(
            parse_series_line(&zero_line, &zero_key).unwrap().unwrap(),
            ("20261016".into(), 0.0, sha256_hex(zero_line.as_bytes()))
        );
        assert_eq!(
            parse_series_line(&format!("{ts},102235,102235,102235,102250,1"), &zero_key)
                .unwrap_err()
                .to_string(),
            "invalid candle OHLC for 0000Y0"
        );
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_catalogs(&root);
        let calendar = MarketCalendarLedger {
            schema_version: 1,
            writer_revision: String::new(),
            generated_at: Utc::now().to_rfc3339(),
            entries: ["20260902", "20260903"]
                .into_iter()
                .map(|date| MarketCalendarEntry {
                    basis: String::new(),
                    market: market.into(),
                    venue: venue.into(),
                    date: date.into(),
                    state: CalendarState::ConfirmedOpen,
                    source: "fixture".into(),
                    proof: calendar_proof("fixture", vec![], vec![date.into()]),
                    boundary_overrides: None,
                    holiday_observation: None,
                })
                .collect(),
        };
        write_json_durable(&market_ledger_path(&root), &calendar).unwrap();
        fs::create_dir_all(root.join("candle-store")).unwrap();
        write(
            &root.join(&coordinate),
            &format!(
                "{}{}",
                candle_line("20260902", 10.0),
                candle_line("20260903", 0.0)
            ),
        );
        // N7-D: only directly attributed, WAL-committed daily zero is proof.
        let daily_path = root.join(&coordinate);
        let daily = crate::candle_csv::read(&daily_path)
            .unwrap()
            .iter()
            .map(|r| r.candle)
            .collect::<Vec<_>>();
        let raw = "{}";
        let attributed = crate::candle_provenance::attribute_with(
            &root.to_string_lossy(),
            &coordinate,
            &daily,
            "D",
            vec![crate::candle_ingestion::ProviderProof {
                provider: "ls".into(),
                endpoint_tr: if market == "us" {"g3204"} else {"t8451"}.into(),
                raw_response: raw.into(),
                response_hash: sha256_hex(raw.as_bytes()),
                end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
                ..Default::default()
            }],
        )
        .unwrap();
        crate::candle_wal::merge(
            &crate::series_ledger_store::legacy_write(&root.to_string_lossy()).unwrap(),
            &root.to_string_lossy(),
            &daily_path,
            attributed,
            "D",
            crate::candle_wal::MergeMode::Upsert,
        )
        .unwrap();
        let minute = format!(
            "{},10,11,9,10,1\n",
            New_York
                .with_ymd_and_hms(2026, 9, 2, 10, 0, 0)
                .unwrap()
                .timestamp()
        );
        write(&root.join(&minute_coordinate), &minute);
        let summary = reconcile_recent_series(
            &root.to_string_lossy(),
            &calendar,
            &[],
            Utc.with_ymd_and_hms(2026, 9, 4, 0, 0, 0).unwrap(),
            ReconcileLimits {
                max_series: 10,
                max_bytes: 10_000_000,
                max_entries: 100,
                max_wall_seconds: 60,
            },
        )
        .unwrap();
        let ledger: SeriesDateLedger =
            serde_json::from_slice(&fs::read(series_ledger_path(&root)).unwrap()).unwrap();
        let state = |timeframe: &str, date: &str| {
            ledger
                .series
                .iter()
                .find(|series| series.timeframe == timeframe)
                .unwrap()
                .dates
                .iter()
                .find(|entry| entry.trading_date == date)
                .unwrap()
        };
        assert_eq!(state("D", "20260902").state, SeriesDateState::Complete);
        assert_eq!(state("1m", "20260902").state, SeriesDateState::Complete);
        assert_eq!(state("1m", "20260903").state, SeriesDateState::NoTrade);
        assert_eq!(
            state("1m", "20260903").proof_kind,
            "no_trade_proved_by_daily"
        );
        assert!(summary.scan_complete);
        assert!(ledger.scan_complete);
        let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn w4c_today_zero_daily_then_received_minute_changes_no_trade_to_complete() {
        for (market,venue,symbol) in [("kr","krx","005930"),("us","regular","AAPL")] {
            let root=temp_root(&format!("w4c-today-{market}"));
            let _owner=crate::series_ledger_store::test_owner(&root);write_catalogs(&root);
            let axis=if market=="us" {"us"} else {"krx"};
            let day="20260903";
            let calendar=MarketCalendarLedger {schema_version:1,writer_revision:String::new(),generated_at:String::new(),entries:vec![MarketCalendarEntry {
                basis:String::new(),market:market.into(),venue:venue.into(),date:day.into(),state:CalendarState::ConfirmedOpen,source:"fixture".into(),
                proof:calendar_proof("fixture",vec![],vec![day.into()]),boundary_overrides:None,holiday_observation:None }]};
            write_json_durable(&market_ledger_path(&root),&calendar).unwrap();
            let coordinate=format!("candle-store/{axis}/D/{symbol}.csv");let daily_path=root.join(&coordinate);
            let daily=vec![crate::candle::Candle::new(day_ts(day),10.,10.,10.,10.,0.)];
            let attributed=crate::candle_provenance::attribute_with(root.to_str().unwrap(),&coordinate,&daily,"D",vec![crate::candle_ingestion::ProviderProof {
                provider:"ls".into(),endpoint_tr:if market=="us" {"g3204"} else {"t8451"}.into(),raw_response:"{}".into(),response_hash:sha256_hex(b"{}"),
                end_proof:Some(crate::candle_ingestion::EndProof::TrContN),..Default::default() }]).unwrap();
            crate::candle_wal::merge(&crate::series_ledger_store::legacy_write(root.to_str().unwrap()).unwrap(),root.to_str().unwrap(),&daily_path,attributed,"D",crate::candle_wal::MergeMode::Upsert).unwrap();
            let minute_path=root.join(format!("candle-store/{axis}/1m/{symbol}.csv"));write(&minute_path,"");
            let zone=if market=="us" {New_York} else {chrono_tz::Asia::Seoul};
            let now=zone.with_ymd_and_hms(2026,9,3,10,0,0).unwrap().with_timezone(&Utc);
            let state=|at| {
                reconcile_recent_series(root.to_str().unwrap(),&calendar,&[],at,ReconcileLimits {max_series:10,max_bytes:10_000_000,max_entries:100,max_wall_seconds:60}).unwrap();
                let ledger:SeriesDateLedger=serde_json::from_slice(&fs::read(series_ledger_path(&root)).unwrap()).unwrap();
                ledger.series.iter().find(|series|series.timeframe=="1m").unwrap().dates.iter().find(|entry|entry.trading_date==day).unwrap().clone()
            };
            let empty=state(now);assert_eq!(empty.state,SeriesDateState::NoTrade);assert_eq!(empty.observed_rows,0);
            let received=crate::candle::Candle::new(now.timestamp()-60,10.,15.,9.,14.,3.);
            crate::candle_wal::merge(&crate::series_ledger_store::legacy_write(root.to_str().unwrap()).unwrap(),root.to_str().unwrap(),&minute_path,vec![crate::candle_csv::Row::legacy(received)],"1m",crate::candle_wal::MergeMode::Upsert).unwrap();
            let actual=state(now+chrono::Duration::minutes(1));assert_eq!(actual.state,SeriesDateState::Complete);assert_eq!(actual.observed_rows,1);
            assert_eq!(crate::candle_csv::read(&minute_path).unwrap().iter().map(|row|row.candle).collect::<Vec<_>>(),vec![received]);
            assert_eq!(crate::candle_csv::read(&daily_path).unwrap()[0].candle.volume,0.);
            let _=fs::remove_dir_all(root);
        }
    }

    #[test]
    fn degate_reconcile_preserves_received_period_rows_without_calendar() {
        let root = temp_root("degate-reconcile");
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_catalogs(&root);
        let text = candle_line("20260903", 7.0);
        for period in ["D", "W", "M", "Y"] {
            write(&root.join(format!("candle-store/krx/{period}/005930.csv")), &text);
        }
        let calendar = MarketCalendarLedger { schema_version: 2, writer_revision: String::new(),
            generated_at: String::new(), entries: vec![] };
        reconcile_recent_series(root.to_str().unwrap(), &calendar, &[],
            Utc.with_ymd_and_hms(2026,9,4,0,0,0).unwrap(), ReconcileLimits { max_series: 10, max_bytes: 10_000_000, max_entries: 100, max_wall_seconds: 60 }).unwrap();
        let ledger: SeriesDateLedger = serde_json::from_slice(&fs::read(series_ledger_path(&root)).unwrap()).unwrap();
        assert_eq!(ledger.series.len(), 4);
        for series in ledger.series {
            assert_eq!(series.dates.len(), 1);
            assert_eq!((series.dates[0].state.clone(), series.dates[0].observed_rows), (SeriesDateState::Complete, 1));
            assert_eq!(series.dates[0].calendar_proof_id, "");
            assert_eq!(fs::read_to_string(root.join(series.store_ref)).unwrap(), text);
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reconcile_cap_retains_last_good_ledger() {
        let root = temp_root("cap");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_catalogs(&root);
        fs::create_dir_all(root.join("candle-store")).unwrap();
        write(
            &root.join("candle-store/us/D/AAPL.csv"),
            &candle_line("20260903", 1.0),
        );
        write(
            &root.join("candle-store/us/W/AAPL.csv"),
            &candle_line("20260828", 1.0),
        );
        let old_path = series_ledger_path(&root);
        write(&old_path, "last-good\n");
        let calendar = MarketCalendarLedger {
            schema_version: 1,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries: vec![],
        };
        let error = reconcile_recent_series(
            &root.to_string_lossy(),
            &calendar,
            &[],
            Utc::now(),
            ReconcileLimits {
                max_series: 1,
                max_bytes: 10_000_000,
                max_entries: 100,
                max_wall_seconds: 60,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("series cap"));
        assert_eq!(fs::read_to_string(old_path).unwrap(), "last-good\n");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reconcile_entry_cap_retains_last_good_and_removes_temporary() {
        let root = temp_root("entry-cap");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_catalogs(&root);
        write(
            &root.join("candle-store/us/W/AAPL.csv"),
            &candle_line("20260903", 1.0),
        );
        let last_good = b"entry-cap-last-good\n";
        write(
            &series_ledger_path(&root),
            std::str::from_utf8(last_good).unwrap(),
        );
        let calendar = MarketCalendarLedger {
            schema_version: 1,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries: vec![MarketCalendarEntry {
                basis: String::new(),
                market: "us".into(),
                venue: "regular".into(),
                date: "20260903".into(),
                state: CalendarState::ConfirmedOpen,
                source: "fixture".into(),
                proof: calendar_proof("fixture", vec![], vec!["20260903".into()]),
                boundary_overrides: None,
                holiday_observation: None,
            }],
        };

        let error = reconcile_recent_series(
            &root.to_string_lossy(),
            &calendar,
            &[],
            Utc.with_ymd_and_hms(2026, 9, 4, 0, 0, 0).unwrap(),
            ReconcileLimits {
                max_series: 10,
                max_bytes: 10_000_000,
                max_entries: 0,
                max_wall_seconds: 60,
            },
        )
        .unwrap_err();

        assert!(error.to_string().contains("reconcile entry cap exceeded"));
        assert_last_good_and_no_replacement(&root, last_good);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reconcile_byte_cap_retains_last_good_and_removes_temporary() {
        let root = temp_root("byte-cap");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_catalogs(&root);
        write(
            &root.join("candle-store/us/W/AAPL.csv"),
            &candle_line("20260903", 1.0),
        );
        let last_good = b"byte-cap-last-good\n";
        write(
            &series_ledger_path(&root),
            std::str::from_utf8(last_good).unwrap(),
        );
        let calendar = MarketCalendarLedger {
            schema_version: 1,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries: vec![],
        };

        let error = reconcile_recent_series(
            &root.to_string_lossy(),
            &calendar,
            &[],
            Utc.with_ymd_and_hms(2026, 9, 4, 0, 0, 0).unwrap(),
            ReconcileLimits {
                max_series: 10,
                max_bytes: 1,
                max_entries: 100,
                max_wall_seconds: 60,
            },
        )
        .unwrap_err();

        assert!(error.to_string().contains("reconcile byte cap exceeded"));
        assert_last_good_and_no_replacement(&root, last_good);
        let _ = fs::remove_dir_all(root);
    }

    fn n14_finnhub_raw() -> Vec<u8> {
        let mut raw = fs::read(
            calendar_contract::contract_dir()
                .join("fixtures/market-calendar/finnhub-market-holiday-US.json"),
        )
        .unwrap();
        // The tracked text fixture has one packaging newline; replay the
        // preserved 5,636-byte HTTP entity exactly.
        if raw.last() == Some(&b'\n') {
            raw.pop();
        }
        assert_eq!(raw.len(), 5_636);
        assert_eq!(
            sha256_hex(&raw),
            "b3e6cb4e846fd717d1e11f1c2138cf83ea5bb7e702c77e3765dd1cdfa2289367"
        );
        raw
    }

    pub(super) fn n14_install_finnhub(
        root: &Path,
        date: &str,
        attempted_at: &str,
    ) -> ProviderCalendarRecord {
        let raw = n14_finnhub_raw();
        let response_hash = sha256_hex(&raw);
        let raw_ref = format!("shared/market-calendar/provider-raw/{response_hash}.json");
        let request_hash = finnhub_semantic_request_hash();
        let (observations, coverage) = parse_finnhub_holiday_raw(
            &raw,
            attempted_at.into(),
            &raw_ref,
            &response_hash,
            &request_hash,
        )
        .unwrap();
        let record = ProviderCalendarRecord {
            schema_version: 2,
            provider: "finnhub".into(),
            market: "us".into(),
            venue: "regular".into(),
            date: date.into(),
            endpoint: "/api/v1/stock/market-holiday".into(),
            tr: "finnhub-market-holiday".into(),
            request: BTreeMap::from([("exchange".into(), "US".into())]),
            request_hash,
            attempted_at: attempted_at.into(),
            response_hash: response_hash.clone(),
            raw_response_ref: raw_ref,
            schema_ok: true,
            completed: true,
            end_proof: "complete_explicit_date_snapshot".into(),
            rows_total: observations.len(),
            holiday_observations: observations,
            coverage: Some(coverage),
            ..Default::default()
        };
        write(
            &root.join(format!(
                "shared/market-calendar/provider-raw/{response_hash}.json"
            )),
            std::str::from_utf8(&raw).unwrap(),
        );
        write_json_durable(
            &root.join(format!(
                "shared/market-calendar/provider-cache/{FINNHUB_HOLIDAY_PROVIDER}/{date}.json"
            )),
            &record,
        )
        .unwrap();
        record
    }

    #[test]
    fn n14_a_finnhub_raw_replay_closes_labor_day_and_records_early_close_only() {
        let root = temp_root("n14-finnhub");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            write(
                &root.join(format!("candle-store/index/us/D/{symbol}.csv")),
                &format!(
                    "{}{}",
                    candle_line("20260902", 1.0),
                    candle_line("20261127", 1.0)
                ),
            );
        }
        let observed_at = "2026-09-08T00:00:00Z";
        let record = n14_install_finnhub(&root, "20260907", observed_at);
        assert_eq!(record.holiday_observations.len(), 62);
        assert_eq!(
            record.coverage.as_ref().unwrap().observed_years,
            vec![2023, 2024, 2025, 2026, 2027]
        );
        assert!(record.coverage.as_ref().unwrap().coverage_years.is_empty());
        let full = &record.holiday_observations["20260907"];
        assert_eq!(full.kind, "full_close");
        assert_eq!(full.regular_close_local, None);
        let early = &record.holiday_observations["20261127"];
        assert_eq!(early.kind, "early_close");
        assert_eq!(early.regular_close_local.as_deref(), Some("13:00"));
        assert_eq!(early.after_close_local, None);

        let ledger = reconcile_market_calendar(
            &root.to_string_lossy(),
            Utc.with_ymd_and_hms(2026, 9, 8, 1, 0, 0).unwrap(),
        )
        .unwrap();
        let labor = ledger
            .entries
            .iter()
            .find(|entry| entry.market == "us" && entry.date == "20260907")
            .unwrap();
        assert_eq!(labor.state, CalendarState::ConfirmedClosed);
        let shortened = ledger
            .entries
            .iter()
            .find(|entry| entry.market == "us" && entry.date == "20261127")
            .unwrap();
        assert_eq!(shortened.state, CalendarState::ConfirmedOpen);
        assert!(shortened.boundary_overrides.is_none());
        assert_eq!(
            shortened
                .holiday_observation
                .as_ref()
                .and_then(|observation| observation.regular_close_local.as_deref()),
            Some("13:00")
        );
        let response = query_market_calendar(
            &root.to_string_lossy(),
            "us",
            None,
            "2026-09-07",
            Utc.with_ymd_and_hms(2026, 9, 8, 1, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(response.state, CalendarState::ConfirmedClosed);
        assert_eq!(response.reason, "explicit_holiday");
        assert_eq!(response.refresh_status, "fresh");
        assert!(response.coverage.unwrap().coverage_years.is_empty());
        let absent = query_market_calendar(
            &root.to_string_lossy(),
            "us",
            Some("regular"),
            "20260912",
            Utc.with_ymd_and_hms(2026, 9, 8, 1, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(absent.state, CalendarState::ConfirmedClosed);
        assert_eq!(absent.proof.unwrap().kind, weekend_rules::KIND);
        // A missing weekday is still unknown; explicit-date holiday coverage
        // plus weekend rules must not imply an ordinary open day.
        let weekday = query_market_calendar(
            &root.to_string_lossy(),
            "us",
            Some("regular"),
            "20260914",
            Utc.with_ymd_and_hms(2026, 9, 8, 1, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(weekday.state, CalendarState::Unverified);
        assert_eq!(weekday.reason, "evidence_absent");
        assert!(
            query_market_calendar(&root.to_string_lossy(), "kr", None, "20260924", Utc::now())
                .unwrap_err()
                .to_string()
                .starts_with("invalid_request:")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn n14_a_conflict_resolver_is_order_invariant_and_rule_immune() {
        let raw = n14_finnhub_raw();
        let hash = sha256_hex(&raw);
        let raw_ref = format!("shared/market-calendar/provider-raw/{hash}.json");
        let (observations, _) = parse_finnhub_holiday_raw(
            &raw,
            "2026-09-08T00:00:00Z".into(),
            &raw_ref,
            &hash,
            &finnhub_semantic_request_hash(),
        )
        .unwrap();
        let open = MarketCalendarEntry {
            basis: "confirmed".into(),
            market: "us".into(),
            venue: "regular".into(),
            date: "20260907".into(),
            state: CalendarState::ConfirmedOpen,
            source: "fixture:positive".into(),
            proof: calendar_proof(
                "fixture_positive",
                vec!["open".into()],
                vec!["a".repeat(64)],
            ),
            boundary_overrides: None,
            holiday_observation: None,
        };
        let closed = MarketCalendarEntry {
            basis: "confirmed".into(),
            state: CalendarState::ConfirmedClosed,
            source: FINNHUB_HOLIDAY_SOURCE.into(),
            proof: calendar_proof(
                "finnhub_explicit_full_close",
                vec!["closed".into()],
                vec!["b".repeat(64)],
            ),
            holiday_observation: Some(observations["20260907"].clone()),
            ..open.clone()
        };
        let dual_zero = MarketCalendarEntry {
            source: "ls:exact-date-zero".into(),
            holiday_observation: None,
            proof: calendar_proof(
                "us_exact_date_provider",
                vec!["dual_zero".into()],
                vec!["d".repeat(64)],
            ),
            ..closed.clone()
        };
        let rule = MarketCalendarEntry {
            state: CalendarState::RuleProjectedOpen,
            basis: "rule_projected".into(),
            source: "rule".into(),
            proof: calendar_proof("rule", vec!["rule".into()], vec![]),
            ..open.clone()
        };
        let mut inputs = [open.clone(), closed, dual_zero, rule];
        for (i, entry) in inputs.iter_mut().enumerate() {
            entry.proof.provider_record_refs = vec![format!("record-{i}")];
            entry.proof.raw_response_refs = vec![format!("raw-{i}")];
            entry.proof.request_hashes = vec![sha256_hex(format!("request-{i}").as_bytes())];
            entry.proof.response_hashes = vec![sha256_hex(format!("response-{i}").as_bytes())];
            entry.proof.end_proofs = vec![format!("terminal-{i}")];
            entry.proof = finalize_calendar_proof(entry.proof.clone());
        }
        let expected = resolve_calendar_evidence(inputs.to_vec());
        let mut count = 0;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        if BTreeSet::from([a, b, c, d]).len() != 4 {
                            continue;
                        }
                        let result = resolve_calendar_evidence(
                            [a, b, c, d].map(|i| inputs[i].clone()).to_vec(),
                        );
                        assert_eq!(
                            serde_json::to_vec(&result).unwrap(),
                            serde_json::to_vec(&expected).unwrap()
                        );
                        count += 1;
                    }
                }
            }
        }
        assert_eq!(count, 24);
        assert_eq!(expected.state, CalendarState::Unverified);
        assert_eq!(expected.basis, "unverified");
        assert_eq!(
            expected.proof.source_refs,
            vec!["closed", "dual_zero", "open"]
        );
        assert!(expected.holiday_observation.is_some());
        for refs in [
            &expected.proof.provider_record_refs,
            &expected.proof.raw_response_refs,
            &expected.proof.request_hashes,
            &expected.proof.response_hashes,
            &expected.proof.end_proofs,
            &expected.proof.source_row_hashes,
        ] {
            assert_eq!(refs.len(), 3);
        }
        let early = MarketCalendarEntry {
            date: "20261127".into(),
            state: CalendarState::Unverified,
            source: FINNHUB_HOLIDAY_SOURCE.into(),
            proof: calendar_proof("finnhub_early_close_metadata", vec!["early".into()], vec![]),
            holiday_observation: Some(observations["20261127"].clone()),
            ..open.clone()
        };
        let regular = MarketCalendarEntry {
            date: "20261127".into(),
            ..open
        };
        assert_eq!(
            resolve_calendar_evidence(vec![early.clone(), regular.clone()]),
            resolve_calendar_evidence(vec![regular, early])
        );
    }

    #[test]
    fn n14_a_reader_rejects_raw_axis_time_tampering_and_writer_downgrade() {
        let root = temp_root("n14-tamper");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        n14_install_finnhub(&root, "20260907", "2026-09-08T00:00:00Z");
        let ledger = reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        let labor = ledger
            .entries
            .iter()
            .find(|entry| entry.market == "us" && entry.date == "20260907")
            .unwrap();
        let observation = labor.holiday_observation.as_ref().unwrap();
        assert!(
            validate_holiday_observation(&root, "kr", "regular", "20260907", observation).is_err()
        );
        let mut time_tamper = observation.clone();
        time_tamper.coverage.observed_at = "not-a-time".into();
        assert!(
            validate_holiday_observation(&root, "us", "regular", "20260907", &time_tamper).is_err()
        );
        fs::write(
            root.join(format!(
                "shared/market-calendar/provider-raw/{}.json",
                observation.proof.raw_response_hash
            )),
            b"{}",
        )
        .unwrap();
        let loaded = load_market_calendar(&root.to_string_lossy()).unwrap();
        assert_eq!(
            loaded
                .entries
                .iter()
                .find(|entry| entry.market == "us" && entry.date == "20260907")
                .unwrap()
                .state,
            CalendarState::Unverified
        );

        // Both supported observation schemas must reject tampered raw on write.
        for schema_version in [2, 3] {
            let mut tampered = ledger.clone();
            tampered.schema_version = schema_version;
            assert_eq!(
                write_market_ledger(&root, &tampered, 1_000_000, 10_000)
                    .unwrap_err().to_string(),
                "holiday raw hash mismatch",
            );
        }
        let mut old_v2 = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: String::new(),
            generated_at: "2026-09-08T00:00:00Z".into(),
            entries: Vec::new(),
        };
        assert!(write_market_ledger(&root, &old_v2, 1_000_000, 10).is_err());
        write_json_durable(&market_ledger_path(&root), &old_v2).unwrap();
        assert!(
            load_market_calendar(&root.to_string_lossy()).is_ok(),
            "metadata-free old v2 remains readable"
        );
        old_v2.writer_revision = HOLIDAY_WRITER_REVISION.into();
        assert!(write_market_ledger(&root, &old_v2, 1_000_000, 10).is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn n14_a_invalid_new_snapshot_retains_last_good_and_reports_failed_refresh() {
        let root = temp_root("n14-last-good");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_index_files(&root);
        let mut invalid = n14_install_finnhub(&root, "20260907", "2026-09-08T00:00:00Z");
        invalid.date = "20260908".into();
        invalid.attempted_at = "2026-09-09T00:00:00Z".into();
        invalid.response_hash = "0".repeat(64);
        invalid.raw_response_ref = format!(
            "shared/market-calendar/provider-raw/{}.json",
            invalid.response_hash
        );
        write_json_durable(
            &root.join(format!(
                "shared/market-calendar/provider-cache/{FINNHUB_HOLIDAY_PROVIDER}/20260908.json"
            )),
            &invalid,
        )
        .unwrap();
        write_json_durable(
            &root.join("shared/market-calendar/provider-status/finnhub-us-holiday.json"),
            &serde_json::json!({
                "schema_version":1,"provider":FINNHUB_HOLIDAY_PROVIDER,
                "attempted_at":"2026-09-09T00:00:00Z","status":"unavailable","reason":"schema"
            }),
        )
        .unwrap();
        reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
        let response = query_market_calendar(
            &root.to_string_lossy(),
            "us",
            None,
            "20260907",
            Utc.with_ymd_and_hms(2026, 9, 9, 1, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(response.state, CalendarState::ConfirmedClosed);
        assert_eq!(response.refresh_status, "failed_last_good");
        let _ = fs::remove_dir_all(root);
    }

    #[allow(dead_code)]
    fn request_fixture() -> IngestionRequest {
        IngestionRequest {
            request_id: "fixture".into(),
            key: IngestionKey {
                asset: "equity_us".into(),
                market: "us".into(),
                symbol: "AAPL".into(),
                timeframe: "1m".into(),

                physical_id: None,
                identity_map_revision: None,},
            source: "ls:g3203".into(),
            request_source: "consumer_store_miss".into(),
            seed_depth_days: 30,
            required_start_ts: None,
            required_end_ts: None,
            resolver: None,
            state: RequestState::Completed,
            attempt: 1,
            progress_percent: 100,
            checkpoint: Checkpoint::default(),
            error: None,
            restarted_from: None,
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
        }
    }
}

#[cfg(test)]
mod degate_tests {
    use super::*;

    #[test]
    fn wal_projection_preserves_old_proof_and_adds_two_proof_optional_rows() {
        let root_dir = crate::test_temp::TestTempDir::new("degate-project");
        let root = root_dir.to_path_buf();
        fs::create_dir_all(&root).unwrap();
        let coordinate = "candle-store/krx/D/005930.csv";
        let row = |date: &str, close| {
            let ts = NaiveDate::parse_from_str(date, "%Y%m%d").unwrap()
                .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            crate::candle_csv::Row::legacy(crate::candle::Candle::new(ts, 100.0, 125.0, 90.0, close, 7.0))
        };
        let old_rows = [row("20250102", 101.0)];
        let mut old = project_wal_coordinate(root.to_str().unwrap(), coordinate, None, &old_rows, None).unwrap();
        old.dates[0].calendar_proof_id = "existing-proof".into();
        let old_bytes = serde_json::to_vec(&old).unwrap();
        let old = serde_json::from_slice(&old_bytes).unwrap();
        let rows = [old_rows[0].clone(), row("20250103", 112.0), row("20250104", 120.0)];
        let projected = project_wal_coordinate(root.to_str().unwrap(), coordinate, Some(old), &rows, None).unwrap();
        let reread: SeriesLedgerSeries = serde_json::from_slice(&serde_json::to_vec(&projected).unwrap()).unwrap();
        assert_eq!(reread.dates.iter().map(|d| (d.trading_date.as_str(), d.calendar_proof_id.as_str(), d.state.clone(), d.observed_rows)).collect::<Vec<_>>(), vec![
            ("20250102", "existing-proof", SeriesDateState::Complete, 1),
            ("20250103", "", SeriesDateState::Complete, 1),
            ("20250104", "", SeriesDateState::Complete, 1),
        ]);
        assert_eq!(reread.dates[1].observed_rows_hash, sha256_hex(rows[1].row_hash.as_bytes()));
        let failed = project_wal_coordinate(root.to_str().unwrap(), coordinate, Some(reread), &rows, Some("provider_failure")).unwrap();
        assert!(failed.dates.iter().all(|d| d.state == SeriesDateState::Retry && d.last_error_class.as_deref() == Some("provider_failure")));
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod nxt_cutover_startup_tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn write(root: &Path, v: serde_json::Value) {
        let d = root.join("shared/market-calendar");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("nxt-cutover.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    }
    fn v4(rev: &str) -> serde_json::Value {
        let mut b = serde_json::json!({"schema_version":4,"mode":"official","producer_revision":rev,
            "reader_revisions":{"rust":rev,"go":rev},"verified_at":"2026-10-14T00:00:00Z"});
        for (k, f) in [
            ("candle_slot_contract_sha256", "candle-slot-contract.json"),
            ("schedule_contract_sha256", "domestic-session-contract.json"),
            ("official_schema_sha256", "official-calendar-v1.schema.json"),
        ] {
            let bytes = fs::read(calendar_contract::contract_dir().join(f)).unwrap();
            b[k] = serde_json::json!(format!("{:x}", Sha256::digest(bytes)));
        }
        b
    }

    #[test]
    fn official_v4_valid_binding_loads_without_watermark() {
        let test = "data_integrity_ledger::nxt_cutover_startup_tests::official_v4_valid_binding_loads_without_watermark";
        if std::env::var("BT71_FIXTURE").ok().as_deref() != Some(test) {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("BT71_FIXTURE", test)
                .env("IMAGE_REVISION", "source-checkout")
                .output()
                .unwrap();
            assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed;"));
            return;
        }
        let dir = crate::test_temp::TestTempDir::new("bt71-v4-ok");
        let root = dir.to_path_buf();
        write(&root, v4("source-checkout"));
        assert_eq!(
            classify_nxt_cutover_startup(&root),
            NxtCutoverStartupStatus::OfficialLoaded { verified_at: "2026-10-14T00:00:00Z".into() }
        );
    }

    #[test]
    fn official_v4_revision_mismatch_reports_real_reason() {
        let dir = crate::test_temp::TestTempDir::new("bt71-v4-bad");
        let root = dir.to_path_buf();
        write(&root, v4("5d214254aaaaaaaa"));
        match classify_nxt_cutover_startup(&root) {
            NxtCutoverStartupStatus::OfficialUnavailable(m) => {
                assert!(m.contains("official reader revision"), "{m}");
                assert!(!m.contains("missing field watermark"), "{m}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn legacy_v3_valid_watermark_loads() {
        let test = "data_integrity_ledger::nxt_cutover_startup_tests::legacy_v3_valid_watermark_loads";
        if std::env::var("BT71_FIXTURE").ok().as_deref() != Some(test) {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env("BT71_FIXTURE", test)
                .env("IMAGE_REVISION", "source-checkout")
                .output()
                .unwrap();
            assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed;"));
            return;
        }
        let dir = crate::test_temp::TestTempDir::new("bt71-v3-ok");
        let root = dir.to_path_buf();
        let sha = format!(
            "{:x}",
            Sha256::digest(fs::read(calendar_contract::contract_dir().join("candle-slot-contract.json")).unwrap())
        );
        write(&root, serde_json::json!({"schema_version":3,"watermark":"20250304","verified_at":"2026-10-14T00:00:00Z",
            "walk_ids":["w1"],"candle_slot_contract_sha256":sha,
            "reader_revisions":{"rust":"source-checkout","go":"source-checkout"}}));
        assert_eq!(
            classify_nxt_cutover_startup(&root),
            NxtCutoverStartupStatus::LegacyLoaded { watermark: "20250304".into() }
        );
    }

    #[test]
    fn legacy_v3_and_missing_file_keep_legacy_path() {
        let dir = crate::test_temp::TestTempDir::new("bt71-legacy");
        let root = dir.to_path_buf();
        assert!(matches!(
            classify_nxt_cutover_startup(&root),
            NxtCutoverStartupStatus::LegacyUnavailable(_)
        ));
    }
}

#[cfg(test)]
mod bt147_projection_perf_tests {
    use super::*;

    #[test]
    fn bt147_project_wal_image_3500_rows_is_linear_and_preserves_existing_evidence() {
        let root_dir = crate::test_temp::TestTempDir::new("bt147-proj-3500");
        let root = root_dir.to_path_buf();
        let coordinate = "candle-store/krx/D/005305.csv";
        let start = NaiveDate::from_ymd_opt(2020, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let rows: Vec<_> = (0..3500)
            .map(|i| {
                crate::candle_csv::Row::legacy(crate::candle::Candle::new(
                    start + i as i64 * 86_400,
                    100.0 + (i % 5) as f64,
                    101.0,
                    99.0,
                    100.5,
                    10.0,
                ))
            })
            .collect();
        let started = Instant::now();
        let first = project_wal_image(
            root.to_str().unwrap(),
            coordinate,
            None,
            &rows,
            None,
            false,
        )
        .unwrap();
        let elapsed = started.elapsed();
        eprintln!("BT147 project_wal_image 3500 rows elapsed={elapsed:?}");
        assert_eq!(first.dates.len(), 3500);
        assert!(first
            .dates
            .windows(2)
            .all(|pair| pair[0].trading_date < pair[1].trading_date));
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "3500-row projection must stay linear and fast: {elapsed:?}"
        );

        let mut existing = first;
        existing.dates[0].expected = true;
        existing.dates[0].attempt_count = 7;
        existing.dates[0].next_retry_at = Some("2026-10-25T00:00:00Z".into());
        existing.dates[0].provider_bad_rows = vec!["bad-row".into()];
        existing.dates[0].request_hash = "r".repeat(64);
        existing.dates[0].calendar_proof_id = "cal:kr:regular:20200101".into();
        let second = project_wal_image(
            root.to_str().unwrap(),
            coordinate,
            Some(existing),
            &rows,
            None,
            false,
        )
        .unwrap();
        assert_eq!(second.dates.len(), 3500);
        let preserved = &second.dates[0];
        assert!(preserved.expected);
        assert_eq!(preserved.attempt_count, 7);
        assert_eq!(
            preserved.next_retry_at.as_deref(),
            Some("2026-10-25T00:00:00Z")
        );
        assert_eq!(preserved.provider_bad_rows, vec!["bad-row".to_string()]);
        assert_eq!(preserved.request_hash, "r".repeat(64));
        assert_eq!(preserved.calendar_proof_id, "cal:kr:regular:20200101");
        assert_eq!(preserved.observed_rows, 1);
    }
}
