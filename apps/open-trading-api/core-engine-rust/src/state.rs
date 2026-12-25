//! M2 startup owner is acquired before WAL recovery and retained by the server.
//! Owner failure keeps liveness and blocks ledger writes/readiness; no lazy takeover.
//! N7-D recovers WAL before loading queue snapshots or starting readers/jobs.
//! Starting a worker first was rejected because it could consume a stale cursor
//! while the canonical CSV and N1 projection still needed recovery.
//! Shared engine state — candle cache, proven immutable-history cache, KIS
//! config/auth, HTTP client. N7-F keeps the history proof separate from the
//! live/forming cache so refreshing today's feed never blesses old source data.
//!
//! Track D conclusion: `data_root` is the core-private `/app/data` root with
//! exact `candle-store`, `shared`, `backtester`, and `operations` sub-mounts.
//! A monolithic legacy bind and runtime old/new probing are rejected.

use std::path::Path;

use crate::backtester::JobStore;
use crate::candle::CandleStore;

pub struct EngineState {
    /// Per-stock historical candle cache used by strategy evaluation.
    pub candles: CandleStore,
    /// Confirmed store legs keyed by physical/view axes and filesystem authority proof.
    pub(crate) historical_candles: crate::historical_reader::HistoricalCandleCache,
    /// HTTP client reused for outbound KIS REST calls.
    pub http: reqwest::Client,
    /// LS OpenAPI market-data client. `None` means ordinary market data is
    /// unavailable. The sole exception is the N7-C candle updater's isolated
    /// coordinate fallback through the gateway's exact FHKST03010100 allowlist;
    /// interactive callers still must not fall back to KIS.
    pub ls_auth: Option<crate::ls_rest::LsAuth>,
    /// Durable, provider-neutral seed/backfill queue. P4a exposes status only;
    /// mutation methods remain process-private until the control-plane round.
    pub candle_ingestion: std::sync::Arc<crate::candle_ingestion::CandleIngestionService>,
    /// Core-private filesystem root mounted by docker-compose (`CORE_ENGINE_DATA_DIR` -> `/app/data`).
    pub data_root: String,
    /// Internal API gateway base URL used by background runtimes for holdings/pending lookups.
    pub gateway_internal_url: String,
    /// In-memory backtest job/result store exposed by /api/backtest/*.
    pub backtest_jobs: JobStore,
}

impl EngineState {
    pub fn new() -> Self {
        Self::new_with_ledger_owner().0
    }

    /// Production retains the returned owner through the server's Extension.
    /// An unavailable ledger disables its writers/readiness, not process liveness.
    pub fn new_with_ledger_owner() -> (Self, crate::series_ledger_store::Startup) {
        // Bind the existing configured/fallback folder to this startup cwd.
        // absolute preserves parent components; the owner opens each through
        // dirfds without following symlinks rather than canonicalizing them.
        let data_root = resolve_data_root();
        let _capture = crate::boot_recovery_metrics::Capture::start(true);
        let admission = crate::boot_recovery_metrics::Phase::start("owner_admission");
        let mut ledger = crate::series_ledger_store::Startup::acquire(&data_root);
        admission.finish(ledger.owner.is_some());
        if let Some(owner) = &ledger.owner {
            if let Err(error) = crate::candle_wal::recover_startup(&data_root) {
                if error.is::<crate::candle_store::collection_gate::ShuttingDown>() {
                    // SIGTERM arrived mid-recovery: main exits right after startup
                    // returns. Not a recovery failure, so writes are not latched.
                    tracing::info!("candle WAL startup recovery interrupted by shutdown signal");
                } else {
                    tracing::error!("candle WAL startup recovery failed: {error:#}");
                    ledger.error = Some(format!("candle WAL startup recovery failed: {error:#}"));
                    owner.block_startup_writes(ledger.error.clone().unwrap());
                }
            }
        }
        crate::boot_recovery_metrics::progress(true, if ledger.error.is_some() { "failed" } else { "complete" });
        drop(_capture);
        let http = crate::net_egress::ipv4_client_builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("reqwest client");

        // Candle collection uses gateway KIS credentials; core has no order key.

        let ls_auth = crate::ls_rest::LsAuth::from_env(http.clone())
            .map(|auth| auth.with_shutdown_root(data_root.clone()));
        if ls_auth.is_some() {
            tracing::info!("LS OpenAPI candle source enabled (t8410, adjusted)");
        }

        let candle_ingestion = std::sync::Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&data_root)
                .expect("open candle ingestion ledger"),
        );
        let candle_cache_budget = crate::candle_cache_budget::SharedCandleBudget::new();

        (
            Self {
                candles: CandleStore::with_budget(candle_cache_budget.clone()),
                historical_candles: crate::historical_reader::HistoricalCandleCache::with_budget(
                    candle_cache_budget,
                ),

                http,
                ls_auth,
                candle_ingestion,
                data_root,
                gateway_internal_url: default_gateway_internal_url(),

                backtest_jobs: JobStore::new(),

            },
            ledger,
        )
    }
}

impl Default for EngineState {
    fn default() -> Self {
        Self::new()
    }
}

/// Startup root with the same absolutization `new_with_ledger_owner` applies.
/// `main` resolves it before the engine is built so SIGTERM can be registered
/// against the root the recovery gate checks.
pub(crate) fn resolve_data_root() -> String {
    let configured_root = default_data_root();
    std::path::absolute(&configured_root)
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or(configured_root)
}

pub(crate) fn default_data_root() -> String {
    if let Ok(value) = std::env::var("DATA_ROOT") {
        if !value.trim().is_empty() {
            return value;
        }
    }

    if crate::series_ledger_store::paths::Dir::create_root(Path::new("/app/data")).is_ok() {
        return "/app/data".to_string();
    }

    if Path::new("backtester/templates").exists() {
        return ".data".to_string();
    }
    if Path::new("../backtester/templates").exists() {
        return "../.data".to_string();
    }
    ".data".to_string()
}

fn default_gateway_internal_url() -> String {
    if let Ok(value) = std::env::var("API_GATEWAY_INTERNAL_URL") {
        if !value.trim().is_empty() {
            return value;
        }
    }
    "http://api-gateway:2997".to_string()
}
