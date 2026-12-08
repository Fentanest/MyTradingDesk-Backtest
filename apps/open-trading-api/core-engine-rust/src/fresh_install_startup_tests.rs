//! Fresh-install integration: an empty data root (no ledger, no CSV, no
//! ACTIVE) must boot as physical-v2, keep bad-row state empty, and answer
//! observability as "absent" instead of failing. The same empty sibling
//! `-kis-reimport` directory that docker-compose bind-mounts is present.

use std::sync::Arc;

use crate::{
    data_integrity_ledger::ReconcileLimits,
    series_ledger_store::{RuntimeWritePermit, Startup},
    state::EngineState,
};

#[tokio::test]
async fn fresh_empty_data_root_startup_initializes_new_ledger_bad_rows_and_by_id() {
    let base = crate::test_temp::TestTempDir::new("fresh-empty-root");
    let root = base.join("core");
    std::fs::create_dir_all(&root).unwrap();
    // docker-compose always creates the bind-mounted sibling, even on a new
    // installation; it is empty here and must not be read as an old reimport.
    std::fs::create_dir_all(base.join("core-kis-reimport")).unwrap();
    let root_str = root.to_str().unwrap().to_owned();
    assert!(!root.join("candle-store").exists());
    assert!(!root.join("candle-ingestion/series-date-ledger.json").exists());

    // Real core boot order (main.rs): owner -> WAL recovery -> fresh v2 init ->
    // bad-row migration -> series checkpoint bootstrap.
    let owner = crate::series_ledger_store::open_owner(&root).unwrap();
    crate::candle_wal::recover_all(&root_str).unwrap();
    assert!(crate::series_ledger_store::initialize_empty_new_store(
        &root,
        chrono::Utc::now(),
        ReconcileLimits::from_env(),
    )
    .unwrap());
    crate::provider_bad_rows::ensure_migrated(&root_str).unwrap();
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&root_str).unwrap(),
        ),
        data_root: root_str.clone(),
        gateway_internal_url: String::new(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    crate::data_integrity_ledger::bootstrap(state);

    // Bad rows: embedded seed approvals are not this installation's history.
    let bad_rows = crate::provider_bad_rows::load(&root_str).unwrap();
    assert_eq!(bad_rows.seed_migration.count, 0);
    assert!(bad_rows.items.is_empty());

    // Ledger: the first readiness answer is already physical-v2, and no legacy
    // checkpoint was synthesized.
    let readiness = Startup {
        owner: Some(owner.clone()),
        error: None,
    }
    .readiness();
    assert_eq!(readiness["ready"], true);
    assert_eq!(readiness["selection"], "New");
    assert_eq!(readiness["write"], "new");
    assert!(!root.join("candle-ingestion/series-date-ledger.json").exists());
    assert!(matches!(
        crate::series_ledger_store::runtime_write(&root_str).unwrap(),
        RuntimeWritePermit::New(_)
    ));

    // US by-id storage still enters its own layout on a fresh empty root.
    crate::us_ticker_identity::coords::initialize_by_id_layout(&root_str, "fresh-generation")
        .unwrap();
    assert!(matches!(
        crate::us_ticker_identity::coords::detect_layout(&root_str).unwrap(),
        crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
    ));

    // Observability summary path stays HTTP-200-friendly: absence is a valid
    // state, not a 503.
    let summary =
        crate::ingestion_observability::campaign_summary_for_test(&root_str, "kr_incremental");
    assert_eq!(summary["availability"], "absent");
    assert_eq!(summary["reason"], "checkpoint_absent");
}
