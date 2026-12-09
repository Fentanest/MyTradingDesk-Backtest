use super::*;

use crate::us_ticker_identity::identity_map::{
    ConflictState, IdentityRecord, ValidityBasis,
};
use crate::us_ticker_identity::tests::TempRoot;
use crate::us_ticker_identity::IdentityMapStore;
use axum::{routing::get, Json, Router};
use serde_json::{json, Value};

const TEST_UA: &str = "mytradingdesk-sec-test/1.0 ops@example.invalid";

static SEC_ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// SEC env is process-global, so these tests run one at a time.
fn configure_env(user_agent: Option<&str>) {
    for key in [
        "SEC_EGRESS_DIAGNOSTICS_ROOT",
        "SEC_REQUEST_MIN_INTERVAL_SECONDS",
        "SEC_RECOVERY_FILE_GID",
    ] {
        std::env::remove_var(key);
    }
    match user_agent {
        Some(value) => std::env::set_var("SEC_API_USER_AGENT", value),
        None => std::env::remove_var("SEC_API_USER_AGENT"),
    }
}

/// Listing with 5,000 complete rows (the WTS completeness floor). Fillers use
/// an unmapped exchange, so only explicit extras reach the identity map.
const DEFAULT_FUNDS: &[(u64, &str, &str, &str)] = &[
    (36405, "S000002640", "C000007315", "VTSAX"),
    // Matches the embedded registry seed (cik + series, class verified later).
    (1064642, "S000006973", "C000019999", "SPTM"),
];

fn fixture(extra: &[(&str, &str)]) -> (Value, Value) {
    let rows: Vec<(&str, &str, &str)> = extra
        .iter()
        .map(|(ticker, cik)| (*ticker, *cik, "Nasdaq"))
        .collect();
    listing_fixture(&rows, DEFAULT_FUNDS)
}

fn listing_fixture(
    extra: &[(&str, &str, &str)],
    funds: &[(u64, &str, &str, &str)],
) -> (Value, Value) {
    let fund_rows: Vec<Value> = funds
        .iter()
        .map(|(cik, series, class, symbol)| json!([cik, series, class, symbol]))
        .collect();
    listing_fixture_rows(extra, fund_rows)
}

fn listing_fixture_rows(extra: &[(&str, &str, &str)], fund_rows: Vec<Value>) -> (Value, Value) {
    let mut data = Vec::new();
    for index in 0..5_000u32 {
        data.push(json!([
            900_000 + index,
            format!("Filler {index}"),
            format!("Q{index:04}Z"),
            "NYSE Arca"
        ]));
    }
    for (ticker, cik, exchange) in extra {
        data.push(json!([cik, format!("{ticker} Corp"), ticker, exchange]));
    }
    let exchange = json!({
        "fields": ["cik", "name", "ticker", "exchange"],
        "data": data,
    });
    let funds = json!({
        "fields": ["cik", "seriesId", "classId", "symbol"],
        "data": fund_rows,
    });
    (exchange, funds)
}

async fn serve_files(exchange: Value, funds: Value) -> (Url, tokio::task::JoinHandle<()>) {
    let exchanges = move || {
        let body = exchange.clone();
        async move { Json(body) }
    };
    let funds_route = move || {
        let body = funds.clone();
        async move { Json(body) }
    };
    let app = Router::new()
        .route("/company_tickers_exchange.json", get(exchanges))
        .route("/company_tickers_mf.json", get(funds_route));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let files = Url::parse(&format!("http://{address}/")).unwrap();
    (files, server)
}

fn write_universe(root: &Path, entries: &[(&str, &str)]) {
    let symbols: Vec<crate::us_candle_store::UsSymbol> = entries
        .iter()
        .map(|(symbol, exchange)| crate::us_candle_store::UsSymbol {
            symbol: (*symbol).into(),
            exchcd: if *exchange == "NAS" { "82" } else { "81" }.into(),
            exchange: (*exchange).into(),
            active: true,
            source: vec!["test".into()],
            security_key: None,
            extra: Default::default(),
        })
        .collect();
    let path = crate::us_candle_store::manifest_path(root.to_str().unwrap());
    crate::backfill_util::create_parent(&path).unwrap();
    std::fs::write(path, serde_json::to_vec(&symbols).unwrap()).unwrap();
}

fn completed_series_ledger(
    coordinate: &str,
) -> crate::data_integrity_ledger::SeriesDateLedger {
    use crate::data_integrity_ledger::{
        EligibilityEvidence, ReconcileLimits, SeriesDateEntry, SeriesDateLedger,
        SeriesDateState, SeriesLedgerSeries, SeriesScanStats,
    };
    SeriesDateLedger {
        schema_version: 1,
        reconciled_at: "2026-12-01T00:00:00Z".into(),
        window_start: "2026-11-01".into(),
        window_end: "2026-12-01".into(),
        scan_complete: true,
        stats: SeriesScanStats {
            files_discovered: 1,
            series_scanned: 1,
            bytes_read: 0,
            entries_written: 1,
            limits: ReconcileLimits {
                max_series: 8,
                max_bytes: 1024,
                max_entries: 8,
                max_wall_seconds: 10,
            },
        },
        series: vec![SeriesLedgerSeries {
            asset: "us_equity".into(),
            market: "us".into(),
            venue: "regular".into(),
            symbol: "BTTEST".into(),
            timeframe: "D".into(),
            eligibility: EligibilityEvidence {
                listing_start_date: None,
                listing_start_proof: "test".into(),
                listing_end_date: None,
                listing_end_proof: "test".into(),
                eligibility_start_date: "2026-11-01".into(),
                eligibility_start_proof: "test".into(),
                eligibility_end_date: None,
                eligibility_end_proof: "test".into(),
            },
            store_ref: coordinate.into(),
            dates: vec![SeriesDateEntry {
                provider_bad_rows: Vec::new(),
                trading_date: "20261103".into(),
                state: SeriesDateState::Complete,
                expected: true,
                attempt_count: 1,
                next_retry_at: None,
                last_error_class: None,
                proof_id: "test-proof".into(),
                request_hash: "test-request".into(),
                calendar_proof_id: "test-calendar".into(),
                observed_rows: 1,
                observed_rows_hash: "test-rows".into(),
                proof_kind: "canonical_rows".into(),
            }],
        }],
    }
}

#[tokio::test]
async fn sec_sync_disabled_without_user_agent_leaves_empty_store_untouched() {
    let _env = SEC_ENV.lock().await;
    configure_env(None);
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let files = Url::parse("http://127.0.0.1:9/").unwrap();
    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(report.outcome, SecSyncOutcome::DisabledNoUserAgent);
    assert!(report.reconcile.is_none());
    assert!(matches!(
        coords::detect_layout(root).unwrap(),
        UsStoreLayout::Empty
    ));
    assert!(!coords::identity_dir(root)
        .join("identity-map.json")
        .exists());
    assert!(!coords::layout_marker_path(root).exists());
}

#[tokio::test]
async fn sec_sync_populates_empty_store_and_reconciles_equities_and_funds() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    write_universe(&temp.0, &[("VTSAX", "NAS")]);
    let (exchange, funds) = fixture(&[("AAPL", "320193")]);
    let (files, _server) = serve_files(exchange, funds).await;

    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(report.outcome, SecSyncOutcome::Updated);
    assert!(report.reconcile.is_some());
    assert!(matches!(
        coords::detect_layout(root).unwrap(),
        UsStoreLayout::ByIdV1 { .. }
    ));
    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let map = store.load().unwrap();
    let aapl = map.records().iter().find(|record| record.symbol == "AAPL");
    let aapl = aapl.expect("AAPL registered from SEC listing");
    assert_eq!(
        aapl.security_key().as_str(),
        "cik-0000320193__sym-AAPL__g-001"
    );
    assert_eq!(aapl.validity_basis, ValidityBasis::SecListedUncontested);
    let fund = map
        .records()
        .iter()
        .find(|record| record.symbol == "VTSAX")
        .expect("fund registered with series and class");
    assert_eq!(
        fund.security_key().as_str(),
        "cik-0000036405__s-S000002640__c-C000007315"
    );
    assert_eq!(fund.conflict_state, ConflictState::None);

    // Same snapshot again: no substantive change and no revision bump.
    let revision = map.revision();
    let snapshot = SecTickerSnapshot::load(&coords::identity_dir(root)).unwrap();
    let again = crate::us_ticker_identity::reconcile_sec_snapshot(
        root,
        &snapshot,
        Utc::now(),
    )
    .unwrap();
    assert!(!again.changed);
    assert_eq!(again.revision, revision);

    // A fresh snapshot skips the HTTP call but still runs the idempotent
    // reconcile: unchanged input means 0 writes and an unchanged revision.
    let rerun = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(rerun.outcome, SecSyncOutcome::FreshSnapshot);
    let rerun_summary = rerun
        .reconcile
        .expect("fresh snapshot still reconciles idempotently");
    assert!(!rerun_summary.changed);
    assert_eq!(rerun_summary.revision, revision);
    assert_eq!(store.load().unwrap().revision(), revision);
}

#[tokio::test]
async fn sec_sync_preserves_existing_fallback_key_and_backfills_cik() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let record = IdentityRecord::new("FOO", "NAS", None, None, None, 1).unwrap();
    let key = record.security_key().clone();
    store.register(record).unwrap();
    assert_eq!(key.as_str(), "fb__exch-NAS__sym-FOO__g-001");

    let (exchange, funds) = fixture(&[("FOO", "200000")]);
    let (files, _server) = serve_files(exchange, funds).await;
    sync_and_reconcile_from(&temp.0, &files).await.unwrap();

    let map = store.load().unwrap();
    let record = map.record(&key).expect("issued key survives SEC observation");
    assert_eq!(record.cik.as_deref(), Some("0000200000"));
    assert_eq!(record.security_key(), &key);
    assert_eq!(record.validity_basis, ValidityBasis::FallbackUncontested);
}

#[tokio::test]
async fn sec_sync_marks_conflict_and_demotes_provisional_ledger_dates() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let record =
        IdentityRecord::new("BTTEST", "NYS", Some("0000000001"), None, None, 1).unwrap();
    let key = record.security_key().clone();
    store.register(record).unwrap();
    let revision_before = store.load().unwrap().revision();

    let csv = coords::by_id_csv_path(root, "D", &key).unwrap();
    crate::backfill_util::create_parent(&csv).unwrap();
    std::fs::write(&csv, b"").unwrap();
    let coordinate = coords::by_id_store_ref("D", &key).unwrap();
    let ledger = completed_series_ledger(&coordinate);
    let ledger_path = crate::data_integrity_ledger::series_ledger_path_for_test(root);
    crate::backfill_util::create_parent(&ledger_path).unwrap();
    std::fs::write(&ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();

    let (exchange, funds) = fixture(&[("BTTEST", "2"), ("AAPL", "320193")]);
    let (files, _server) = serve_files(exchange, funds).await;
    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    let summary = report.reconcile.expect("conflict reconcile ran");
    assert_eq!(summary.revision, revision_before + 1);
    assert!(summary.conflicted >= 2, "{summary:?}");

    let map = store.load().unwrap();
    assert_eq!(map.revision(), revision_before + 1);
    let old = map.record(&key).unwrap();
    assert_eq!(old.conflict_state, ConflictState::OverlappingAliasConflict);
    let new = map
        .records()
        .iter()
        .find(|record| {
            record.security_key().as_str() == "cik-0000000002__sym-BTTEST__g-001"
        })
        .expect("new CIK registered separately");
    assert_eq!(new.conflict_state, ConflictState::OverlappingAliasConflict);
    // The cross-exchange conflict must isolate only this symbol; a normal
    // symbol in the same batch still registers unflagged.
    let aapl = map
        .records()
        .iter()
        .find(|record| record.symbol == "AAPL")
        .expect("normal symbol registered in the same batch");
    assert_eq!(aapl.conflict_state, ConflictState::None);
    assert_eq!(
        aapl.security_key().as_str(),
        "cik-0000320193__sym-AAPL__g-001"
    );

    let ledger: crate::data_integrity_ledger::SeriesDateLedger =
        serde_json::from_slice(&std::fs::read(&ledger_path).unwrap()).unwrap();
    let date = &ledger.series[0].dates[0];
    assert_eq!(
        date.state,
        crate::data_integrity_ledger::SeriesDateState::Retry
    );
    assert_eq!(date.proof_kind, "provisional_invalidated");
}

#[tokio::test]
async fn sec_sync_merges_exchange_and_fund_rows_without_self_conflict() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    // Empty store: the sync seeds the registry, then reconciles one ETF listed in
    // both files and one fund already seeded with a series.
    let rows = [
        ("VTSAX", "36405", "Nasdaq"),
        ("SPTM", "1064642", "NYSE American"),
    ];
    let (exchange, funds) = listing_fixture(&rows, DEFAULT_FUNDS);
    let (files, _server) = serve_files(exchange, funds).await;
    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert!(report.reconcile.is_some());

    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let map = store.load().unwrap();
    let vtsax: Vec<_> = map
        .records()
        .iter()
        .filter(|record| record.symbol == "VTSAX")
        .collect();
    assert_eq!(vtsax.len(), 1, "exchange row must not add a second VTSAX");
    assert_eq!(
        vtsax[0].security_key().as_str(),
        "cik-0000036405__s-S000002640__c-C000007315"
    );
    assert_eq!(vtsax[0].conflict_state, ConflictState::None);

    // The registry seed (same cik + series) keeps its issued `u-` key and only
    // gains the verified class; `series_id: None` must never be emitted for it.
    let seed_key: crate::us_ticker_identity::UsSecurityKey =
        "cik-0001064642__s-S000006973__u-SPTM__g-001"
            .parse()
            .unwrap();
    let sptm = map.record(&seed_key).expect("registry seed key preserved");
    assert_eq!(sptm.class_id.as_deref(), Some("C000019999"));
    assert_eq!(sptm.conflict_state, ConflictState::None);
    assert_eq!(
        map.records()
            .iter()
            .filter(|record| record.symbol == "SPTM")
            .count(),
        1
    );
}

#[tokio::test]
async fn sec_sync_isolates_fund_key_collision_without_aborting_batch() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    write_universe(&temp.0, &[("FONE", "NAS"), ("FTWO", "NAS")]);
    let rows = [("AAPL", "320193", "Nasdaq")];
    // Two fund symbols point at one (cik, seriesId, classId); the issued key has
    // no generation suffix, so a generation loop would spin 999 times.
    let funds = [
        (5_000_001u64, "S000009001", "C000009001", "FONE"),
        (5_000_001u64, "S000009001", "C000009001", "FTWO"),
    ];
    let (exchange, funds) = listing_fixture(&rows, &funds);
    let (files, _server) = serve_files(exchange, funds).await;
    let report = sync_and_reconcile_from(&temp.0, &files)
        .await
        .expect("fund key collision must not abort the batch");
    assert!(report.reconcile.is_some());

    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let map = store.load().unwrap();
    let fund_key: crate::us_ticker_identity::UsSecurityKey =
        "cik-0005000001__s-S000009001__c-C000009001"
            .parse()
            .unwrap();
    let fund = map.record(&fund_key).expect("first fund key retained");
    assert_eq!(fund.conflict_state, ConflictState::SameCikSecurityAmbiguous);
    assert!(!map.records().iter().any(|record| record.symbol == "FTWO"));
    let aapl = map
        .records()
        .iter()
        .find(|record| record.symbol == "AAPL")
        .expect("normal symbol registered despite the fund collision");
    assert_eq!(aapl.conflict_state, ConflictState::None);
}

#[tokio::test]
async fn sec_sync_quarantines_blank_symbol_and_invalid_fund_rows_with_diagnostics() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    write_universe(&temp.0, &[("VTSAX", "NAS"), ("SPTM", "NAS")]);
    let fund_rows = vec![
        // Valid fund rows kept in the snapshot and identity map.
        json!([36405, "S000002640", "C000007315", "VTSAX"]),
        json!([1064642, "S000006973", "C000019999", "SPTM"]),
        // Real SEC EDGAR shape (index=3314): a class with no ticker.
        json!([356514, "S000009005", "C000109061", ""]),
        json!([356515, "S000009006", "C000109062", null]),
        json!([356516, "X000009007", "C000109063", "FUNDX"]),
        json!([356517, "S000009008", "X000109064", "FUNDY"]),
        json!([0, "S000009009", "C000109065", "FUNDZ"]),
    ];
    let (exchange, funds) =
        listing_fixture_rows(&[("AAPL", "320193", "Nasdaq")], fund_rows);
    let (files, _server) = serve_files(exchange, funds).await;

    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(report.outcome, SecSyncOutcome::Updated);
    assert!(report.reconcile.is_some());

    let quarantine = &report.funds_quarantine;
    assert_eq!(quarantine.total_rows, 7);
    assert_eq!(quarantine.valid_rows, 2);
    assert_eq!(quarantine.quarantined_rows, 5);
    assert_eq!(quarantine.reasons.get("blank_symbol"), Some(&2));
    assert_eq!(quarantine.reasons.get("invalid_series_id"), Some(&1));
    assert_eq!(quarantine.reasons.get("invalid_class_id"), Some(&1));
    assert_eq!(quarantine.reasons.get("invalid_cik"), Some(&1));
    let sample = quarantine
        .samples
        .iter()
        .find(|sample| sample.row_index == 2 && sample.reason == "blank_symbol")
        .expect("real SEC blank-symbol row sampled");
    assert_eq!(sample.cik.as_deref(), Some("356514"));
    assert_eq!(sample.series_id.as_deref(), Some("S000009005"));
    assert_eq!(sample.class_id.as_deref(), Some("C000109061"));
    assert_eq!(sample.symbol.as_deref(), Some(""));

    // Invalid rows are isolated, not dropped: the empty store still initializes
    // `by-id` and registers the valid symbols only.
    assert!(matches!(
        coords::detect_layout(root).unwrap(),
        UsStoreLayout::ByIdV1 { .. }
    ));
    assert!(coords::layout_marker_path(root).exists());
    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let map = store.load().unwrap();
    for symbol in ["AAPL", "VTSAX", "SPTM"] {
        assert!(
            map.records().iter().any(|record| record.symbol == symbol),
            "{symbol} registered from the valid rows"
        );
    }
    for symbol in ["FUNDX", "FUNDY", "FUNDZ"] {
        assert!(
            !map.records().iter().any(|record| record.symbol == symbol),
            "{symbol} must stay quarantined"
        );
    }

    // Sibling diagnostics file records the same quarantine summary.
    let diagnostics: Value = serde_json::from_slice(
        &std::fs::read(coords::identity_dir(root).join("sec-sync-diagnostics.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(diagnostics["schema_version"], json!(1));
    assert_eq!(diagnostics["outcome"], json!("sec_cik_sync: updated"));
    let recorded: SecListingQuarantine =
        serde_json::from_value(diagnostics["funds_quarantine"].clone()).unwrap();
    assert_eq!(&recorded, quarantine);

    // The snapshot itself keeps exactly the two SEC file keys.
    let snapshot: Value = serde_json::from_slice(
        &std::fs::read(coords::identity_dir(root).join("sec-ticker-snapshot.json")).unwrap(),
    )
    .unwrap();
    let keys: BTreeSet<String> = snapshot
        .as_object()
        .expect("snapshot object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        keys,
        BTreeSet::from([
            "company_tickers_exchange.json".to_owned(),
            "company_tickers_mf.json".to_owned(),
        ])
    );
}

#[tokio::test]
async fn sec_sync_rejects_fund_listing_with_zero_valid_rows() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let fund_rows = vec![json!([356514, "S000009005", "C000109061", ""])];
    let (exchange, funds) =
        listing_fixture_rows(&[("AAPL", "320193", "Nasdaq")], fund_rows);
    let (files, _server) = serve_files(exchange, funds).await;

    let error = sync_and_reconcile_from(&temp.0, &files).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("SEC fund listing has no valid rows"),
        "{error:#}"
    );
    assert!(!coords::identity_dir(root)
        .join("sec-ticker-snapshot.json")
        .exists());
    assert!(!coords::layout_marker_path(root).exists());
    assert!(!coords::identity_dir(root)
        .join("identity-map.json")
        .exists());
}

#[tokio::test]
async fn sec_sync_rejects_fund_listing_schema_row_length_mismatch() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let mut fund_rows = vec![json!([36405, "S000002640", "C000007315", "VTSAX"])];
    // Four declared fields, but this row only has three.
    fund_rows.push(json!([356514, "S000009005", "C000109061"]));
    let (exchange, funds) =
        listing_fixture_rows(&[("AAPL", "320193", "Nasdaq")], fund_rows);
    let (files, _server) = serve_files(exchange, funds).await;

    let error = sync_and_reconcile_from(&temp.0, &files).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("invalid SEC listing schema"),
        "{error:#}"
    );
    assert!(!coords::identity_dir(root)
        .join("sec-ticker-snapshot.json")
        .exists());
}

#[tokio::test]
async fn sec_sync_leaves_legacy_v0_unmigrated() {
    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let legacy = temp.0.join("candle-store/us/D");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("OLD.csv"), b"ts,open,high,low,close,volume\n").unwrap();

    let (exchange, funds) = fixture(&[("AAPL", "320193")]);
    let (files, _server) = serve_files(exchange, funds).await;
    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(report.outcome, SecSyncOutcome::Updated);
    assert!(report.reconcile.is_none());
    assert!(matches!(
        coords::detect_layout(root).unwrap(),
        UsStoreLayout::LegacyV0
    ));
    assert!(!coords::layout_marker_path(root).exists());
    assert!(!coords::identity_dir(root)
        .join("identity-map.json")
        .exists());
    assert!(coords::identity_dir(root)
        .join("sec-ticker-snapshot.json")
        .exists());
}

/// Invoked by loopback_test.py in an isolated process with a scrubbed HTTP
/// environment. The production SEC endpoints cannot be selected here.
#[tokio::test]
#[ignore = "run by sec_sync/loopback_test.py"]
async fn loopback_worker() {
    let root = PathBuf::from(env::var_os("B33B_TEST_ROOT").unwrap());
    let files = Url::parse(&env::var("B33B_TEST_URL").unwrap()).unwrap();
    assert_eq!(files.scheme(), "http");
    assert_eq!(files.host_str(), Some("127.0.0.1"));
    match sync_from(&root, &root, &files).await {
        Ok(outcome) => println!("{}", outcome.diagnostic()),
        Err(error) => println!("sec_cik_sync error: {error:#}"),
    }
}
