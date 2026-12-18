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
async fn sec_sync_acquires_preexisting_readonly_egress_lock() {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::PermissionsExt;

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let diagnostics = temp.0.join("diagnostics");
    std::fs::create_dir_all(&diagnostics).unwrap();
    let lock = diagnostics.join(".sec-egress-rate.lock");
    std::fs::write(&lock, b"").unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o440)).unwrap();
    write_universe(&temp.0, &[("VTSAX", "NAS")]);
    let (exchange, funds) = fixture(&[("AAPL", "320193")]);
    let (files, _server) = serve_files(exchange, funds).await;

    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    assert_eq!(report.outcome, SecSyncOutcome::Updated);
    assert_eq!(
        std::fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
        0o440
    );
    let reopened = std::fs::File::open(&lock).unwrap();
    assert_eq!(
        unsafe { libc::flock(reopened.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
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

fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc = crc.sum();
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[tokio::test]
async fn bt125_submissions_bulk_and_incremental_promote_sec_filing_proven_without_guessing() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus, routing::get, Router};
    use std::sync::Arc;

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));

    for (sym, exch, cik) in [
        ("DELX", "NAS", "0001000001"),
        ("DEBTX", "NYS", "0001000002"),
        ("PDFX", "NAS", "0001000003"),
        ("NODX", "NAS", "0001000004"),
        ("EXPD", "NAS", "0001000005"),
    ] {
        store
            .register(IdentityRecord::new(sym, exch, Some(cik), None, None, 1).unwrap())
            .unwrap();
    }
    write_snapshot_for_active_listings(&coords::identity_dir(root), &[]);

    let sub_delx = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE"],
            "filingDate": ["2024-05-01"],
            "accessionNumber": ["0001354457-24-000101"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        }}
    });
    let sub_debtx = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE"],
            "filingDate": ["2024-05-02"],
            "accessionNumber": ["0001354457-24-000102"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        }}
    });
    let sub_pdfx = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["CERT"],
            "filingDate": ["2025-01-10"],
            "accessionNumber": ["0001354457-25-000103"],
            "primaryDocument": ["PDFX_8A_Cert.pdf"],
            "primaryDocDescription": ["NASDAQ CERTIFICATION"]
        }}
    });
    let sub_nodx = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["8-A12B"],
            "filingDate": ["2025-02-10"],
            "accessionNumber": ["0001000004-25-000104"],
            "primaryDocument": ["nodx-8a12b.htm"],
            "primaryDocDescription": ["8-A12B"]
        }}
    });
    let sub_expd = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["8-A12B"],
            "filingDate": ["2026-06-10"],
            "accessionNumber": ["0001000005-26-000105"],
            "primaryDocument": ["expd-8a12b.htm"],
            "primaryDocDescription": ["8-A12B"]
        }}
    });

    let zip_bytes = Arc::new(build_test_zip(&[
        ("CIK0001000001.json", &serde_json::to_vec(&sub_delx).unwrap()),
        ("CIK0001000002.json", &serde_json::to_vec(&sub_debtx).unwrap()),
        ("CIK0001000003.json", &serde_json::to_vec(&sub_pdfx).unwrap()),
        ("CIK0001000004.json", &serde_json::to_vec(&sub_nodx).unwrap()),
    ]));

    let mut archives_map: HashMap<String, Vec<u8>> = HashMap::new();
    archives_map.insert(
        "1000001/000135445724000101/primary_doc.xml".into(),
        br#"<notificationOfRemoval><exchange><entityName>Nasdaq Stock Market LLC</entityName></exchange><issuer><cik>0001000001</cik><entityName>Delx Inc</entityName></issuer><descriptionClassSecurity>Common Stock, par value $0.001</descriptionClassSecurity><ruleProvision>17 CFR 240.12d2-2(b)</ruleProvision></notificationOfRemoval>"#.to_vec(),
    );
    archives_map.insert(
        "1000002/000135445724000102/primary_doc.xml".into(),
        br#"<notificationOfRemoval><exchange><entityName>New York Stock Exchange LLC</entityName></exchange><issuer><cik>0001000002</cik><entityName>Debt Corp</entityName></issuer><descriptionClassSecurity>5.25% Senior Notes due 2028</descriptionClassSecurity><ruleProvision>17 CFR 240.12d2-2(a)(2)</ruleProvision></notificationOfRemoval>"#.to_vec(),
    );
    archives_map.insert(
        "1000004/000100000425000104/nodx-8a12b.htm".into(),
        b"<html><body>FORM 8-A12B for NODX Common Stock filed February 10, 2025. No trading start date stated.</body></html>".to_vec(),
    );
    archives_map.insert(
        "1000005/000100000526000105/expd-8a12b.htm".into(),
        b"<html><body>FORM 8-A12B: Common Stock (symbol: EXPD) will commence trading on The Nasdaq Stock Market LLC on June 12, 2026.</body></html>".to_vec(),
    );
    let archives_map = Arc::new(archives_map);
    let inc_expd = Arc::new(sub_expd);

    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let sub_handler = {
        let e = inc_expd.clone();
        move |AxumPath(file): AxumPath<String>| {
            let e = e.clone();
            async move {
                if file == "CIK0001000005.json" {
                    (AxumStatus::OK, serde_json::to_vec(&*e).unwrap())
                } else {
                    (
                        AxumStatus::OK,
                        serde_json::to_vec(&json!({"filings":{"recent":{"form":[],"filingDate":[],"accessionNumber":[],"primaryDocument":[]}}})).unwrap(),
                    )
                }
            }
        }
    };
    let arch_handler = {
        let a = archives_map.clone();
        move |AxumPath((cik, acc, doc)): AxumPath<(String, String, String)>| {
            let a = a.clone();
            async move {
                let key = format!("{cik}/{acc}/{doc}");
                match a.get(&key) {
                    Some(bytes) => (AxumStatus::OK, bytes.clone()),
                    None => (AxumStatus::NOT_FOUND, Vec::new()),
                }
            }
        }
    };

    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
    let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
    let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();

    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 5,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts.clone())
        .await
        .unwrap();
    assert!(report.bulk_imported);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.form25_rejected_non_equity, 1);
    assert_eq!(report.cert_pdf_skipped, 1);
    assert_eq!(report.valid_from_explicit_verified, 1);
    assert_eq!(report.valid_from_kept_provisional, 2); // PDFX + NODX
    assert_eq!(report.apply.promoted, 2); // DELX + EXPD

    let map = store.load().unwrap();
    let delx = map.records().iter().find(|r| r.symbol == "DELX").unwrap();
    assert_eq!(delx.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(delx.grade, AttributionGrade::FinalProven);
    assert_eq!(delx.valid_from, None);
    assert_eq!(delx.valid_to, Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()));
    assert_eq!(
        delx.valid_to_basis,
        Some(super::super::identity_map::ValidToBasis::Form25Rule10d)
    );
    let delx_json = serde_json::to_string(delx).unwrap();
    assert!(delx_json.contains(r#""valid_to_basis":"form25_rule_10d""#), "{delx_json}");
    assert!(!delx.evidence_urls.is_empty());

    let debtx = map.records().iter().find(|r| r.symbol == "DEBTX").unwrap();
    assert_eq!(debtx.grade, AttributionGrade::ProvisionalUnverified);
    assert_eq!(debtx.valid_to, None);

    let pdfx = map.records().iter().find(|r| r.symbol == "PDFX").unwrap();
    assert_eq!(pdfx.grade, AttributionGrade::ProvisionalUnverified);
    assert_eq!(pdfx.valid_from, None);

    let nodx = map.records().iter().find(|r| r.symbol == "NODX").unwrap();
    assert_eq!(nodx.grade, AttributionGrade::ProvisionalUnverified);
    assert_eq!(nodx.valid_from, None);

    let expd = map.records().iter().find(|r| r.symbol == "EXPD").unwrap();
    assert_eq!(expd.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(expd.grade, AttributionGrade::FinalProven);
    assert_eq!(expd.valid_from, Some(NaiveDate::from_ymd_opt(2026, 6, 12).unwrap()));
    assert_eq!(expd.valid_to, None);
    assert_eq!(expd.valid_to_basis, None);
    let expd_json = serde_json::to_string(expd).unwrap();
    assert!(!expd_json.contains("valid_to_basis"), "{expd_json}");

    // Ensure temporary bulk zip file was cleaned up.
    let leftover_tmp: Vec<_> = std::fs::read_dir(coords::identity_dir(root))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftover_tmp.is_empty(), "leftover tmp files: {leftover_tmp:?}");

    // Second run is idempotent: no bulk re-download, no re-inspected docs.
    let report2 = sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts)
        .await
        .unwrap();
    assert!(!report2.bulk_imported);
    assert_eq!(report2.documents_inspected, 0);
    assert!(!report2.apply.changed);

    server.abort();
}

#[tokio::test]
async fn bt125_resolves_ia_and_spcx_unexchanged_fund_conflicts_and_preserves_fund_with_candles() {
    use super::super::identity_map::IdentityRecord;

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    write_universe(&temp.0, &[("IA", "NAS"), ("SPCX", "NAS"), ("KEEPF", "NAS")]);

    let store = IdentityMapStore::new(&coords::identity_dir(root));
    // Pre-seed the exact 4 live conflicted rows (IA x2, SPCX x2) plus KEEPF x2 where the fund HAS candles.
    let seed_records = [
        ("IA", "NAS", "0000836690", None, None),
        ("IA", "NAS", "0001592900", Some("S000086881"), Some("C000252537")),
        ("SPCX", "NAS", "0001181412", None, None),
        ("SPCX", "NAS", "0001719812", Some("S000070261"), Some("C000223446")),
        ("KEEPF", "NAS", "0003000001", None, None),
        ("KEEPF", "NAS", "0003000002", Some("S000099999"), Some("C000299999")),
    ];
    let mut map = store.load().unwrap();
    let mut keepf_fund_key = None;
    for (sym, exch, cik, s, c) in seed_records {
        let mut r = IdentityRecord::new(sym, exch, Some(cik), s, c, 1).unwrap();
        r.conflict_state = ConflictState::OverlappingAliasConflict;
        if sym == "KEEPF" && s.is_some() {
            keepf_fund_key = Some(r.security_key().clone());
        }
        map.push_record(r);
    }
    map.bump_revision().unwrap();
    store.publish(&map).unwrap();

    // Put a daily candle file on disk for KEEPF's fund key -> MUST NOT be retired!
    let keepf_csv = coords::by_id_csv_path(root, "D", keepf_fund_key.as_ref().unwrap()).unwrap();
    crate::backfill_util::create_parent(&keepf_csv).unwrap();
    std::fs::write(&keepf_csv, b"ts,open,high,low,close,volume\n").unwrap();

    let (exchange, funds) = listing_fixture(
        &[
            ("IA", "836690", "Nasdaq"),
            ("SPCX", "1181412", "Nasdaq"),
            ("KEEPF", "3000001", "Nasdaq"),
        ],
        &[
            (1_592_900, "S000086881", "C000252537", "IA"),
            (1_719_812, "S000070261", "C000223446", "SPCX"),
            (3_000_002, "S000099999", "C000299999", "KEEPF"),
        ],
    );
    let (files, _server) = serve_files(exchange, funds).await;
    let report = sync_and_reconcile_from(&temp.0, &files).await.unwrap();
    let summary = report.reconcile.expect("reconcile ran");
    assert_eq!(summary.retired_unexchanged_fund_conflicts, 2);
    assert_eq!(summary.conflicts_resolved, 2);

    let after = store.load().unwrap();
    let ia: Vec<_> = after.records().iter().filter(|r| r.symbol == "IA").collect();
    assert_eq!(ia.len(), 1);
    assert_eq!(ia[0].cik.as_deref(), Some("0000836690"));
    assert_eq!(ia[0].conflict_state, ConflictState::None);

    let spcx: Vec<_> = after.records().iter().filter(|r| r.symbol == "SPCX").collect();
    assert_eq!(spcx.len(), 1);
    assert_eq!(spcx[0].cik.as_deref(), Some("0001181412"));
    assert_eq!(spcx[0].conflict_state, ConflictState::None);

    // KEEPF fund had candles on disk -> preserved in conflict (fail-closed).
    let keepf: Vec<_> = after.records().iter().filter(|r| r.symbol == "KEEPF").collect();
    assert_eq!(keepf.len(), 2);
    assert!(keepf.iter().all(|r| r.conflict_state == ConflictState::OverlappingAliasConflict));
}

#[test]
fn bt125_apply_sec_filings_clears_disjoint_reuse_conflict_and_updates_pit_provenance() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));

    let mut old_rec = IdentityRecord::new("REUS", "NAS", Some("0001111111"), None, None, 1).unwrap();
    old_rec.conflict_state = ConflictState::OverlappingAliasConflict;
    let mut new_rec = IdentityRecord::new("REUS", "NAS", Some("0002222222"), None, None, 1).unwrap();
    new_rec.conflict_state = ConflictState::OverlappingAliasConflict;
    let miss_rec = IdentityRecord::new("MISS", "NAS", Some("0003333333"), None, None, 1).unwrap();

    let mut map = store.load().unwrap();
    map.push_record(old_rec);
    map.push_record(new_rec);
    map.push_record(miss_rec);
    map.bump_revision().unwrap();
    store.publish(&map).unwrap();

    // Before SEC filings: REUS and MISS are provisional/conflicted.
    let (_, prov_before) =
        crate::screener::pit_membership_proof(root, false, &["REUS".into(), "MISS".into()]).unwrap();
    assert_eq!(prov_before.us_provisional_candidate_count, Some(2));

    let apply = store
        .apply_sec_filings(&[
            SecFilingLifecycleEvidence {
                cik: "0001111111".into(),
                symbol: Some("REUS".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: None,
                valid_to: Some(NaiveDate::from_ymd_opt(2023, 5, 10).unwrap()),
                form: FilingForm::TwentyFiveNse,
                evidence_url: "https://example.invalid/reus-old-25nse.xml".into(),
            },
            SecFilingLifecycleEvidence {
                cik: "0002222222".into(),
                symbol: Some("REUS".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: Some(NaiveDate::from_ymd_opt(2024, 3, 1).unwrap()),
                valid_to: None,
                form: FilingForm::EightA12B,
                evidence_url: "https://example.invalid/reus-new-8a12b.htm".into(),
            },
            SecFilingLifecycleEvidence {
                cik: "0003333333".into(),
                symbol: Some("MISS".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: None,
                valid_to: Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()),
                form: FilingForm::TwentyFiveNse,
                evidence_url: "https://example.invalid/miss-25nse.xml".into(),
            },
        ])
        .unwrap();
    assert_eq!(apply.promoted, 3);
    assert_eq!(apply.conflicts_resolved, 2);
    assert_eq!(apply.rejected, 0);

    let after = store.load().unwrap();
    let reus: Vec<_> = after.records().iter().filter(|r| r.symbol == "REUS").collect();
    assert_eq!(reus.len(), 2);
    assert!(reus.iter().all(|r| {
        r.conflict_state == ConflictState::None
            && r.validity_basis == ValidityBasis::SecFilingProven
            && r.grade == AttributionGrade::FinalProven
    }));

    // PIT resolution: old life admitted before valid_to, gap rejected, new life admitted after valid_from.
    let d_old = NaiveDate::from_ymd_opt(2023, 5, 1).unwrap();
    let d_gap = NaiveDate::from_ymd_opt(2023, 10, 1).unwrap();
    let d_new = NaiveDate::from_ymd_opt(2024, 3, 15).unwrap();
    assert_eq!(
        coords::resolve_in_map(&after, "REUS", None, d_old, d_old)
            .unwrap()
            .security_key()
            .as_str(),
        "cik-0001111111__sym-REUS__g-001"
    );
    assert!(coords::resolve_in_map(&after, "REUS", None, d_gap, d_gap).is_err());
    assert_eq!(
        coords::resolve_in_map(&after, "REUS", None, d_new, d_new)
            .unwrap()
            .security_key()
            .as_str(),
        "cik-0002222222__sym-REUS__g-001"
    );

    // Provisional count drops to 0, and MISS (no stored candles) triggers honest missing-price disclosure.
    let (_, prov_after) =
        crate::screener::pit_membership_proof(root, false, &["REUS".into(), "MISS".into()]).unwrap();
    assert_eq!(prov_after.us_provisional_candidate_count, Some(0));
    let note = prov_after
        .survivorship_note
        .expect("missing delisted historical prices must be disclosed");
    assert!(note.contains("가격 데이터 미보유"), "{note}");
}

#[tokio::test]
async fn bt125_http_404_and_rate_limit_preserve_bulk_state_and_avoid_poison_pill() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};
    use axum::{
        extract::Path as AxumPath, http::StatusCode as AxumStatus, routing::get, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));

    // Seed 3 provisional symbols:
    // - OKDEL (CIK 0004000001): bulk ZIP has a valid Form 25-NSE (fetched first)
    // - MISSD (CIK 0004000002): bulk ZIP has a Form 25-NSE whose archive doc returns 404 (poison pill)
    // - THROT (CIK 0004000003): bulk ZIP has a Form 25-NSE whose archive doc returns 429
    // - NO404 (CIK 0004000004): NOT in bulk ZIP, incremental CIK JSON returns 404
    for (sym, cik) in [
        ("OKDEL", "0004000001"),
        ("MISSD", "0004000002"),
        ("THROT", "0004000003"),
        ("NO404", "0004000004"),
    ] {
        store
            .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
            .unwrap();
    }
    write_snapshot_for_active_listings(&coords::identity_dir(root), &[]);

    let sub_okdel = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE"],
            "filingDate": ["2024-07-03"],
            "accessionNumber": ["0001354457-24-000201"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        }}
    });
    let sub_missd = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE"],
            "filingDate": ["2024-07-02"],
            "accessionNumber": ["0001354457-24-000202"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        }}
    });
    let sub_throt = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE"],
            "filingDate": ["2024-07-01"],
            "accessionNumber": ["0001354457-24-000203"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        }}
    });

    let zip_bytes = Arc::new(build_test_zip(&[
        ("CIK0004000001.json", &serde_json::to_vec(&sub_okdel).unwrap()),
        ("CIK0004000002.json", &serde_json::to_vec(&sub_missd).unwrap()),
        ("CIK0004000003.json", &serde_json::to_vec(&sub_throt).unwrap()),
    ]));
    let bulk_hits = Arc::new(AtomicUsize::new(0));
    let miss_doc_hits = Arc::new(AtomicUsize::new(0));

    let zip_handler = {
        let z = zip_bytes.clone();
        let hits = bulk_hits.clone();
        move || {
            let body = (*z).clone();
            hits.fetch_add(1, Ordering::SeqCst);
            async move { body }
        }
    };
    let sub_handler = move |AxumPath(file): AxumPath<String>| async move {
        if file == "CIK0004000004.json" {
            (AxumStatus::NOT_FOUND, Vec::new())
        } else {
            (
                AxumStatus::OK,
                serde_json::to_vec(&json!({"filings":{"recent":{"form":[],"filingDate":[],"accessionNumber":[],"primaryDocument":[]}}})).unwrap(),
            )
        }
    };
    let arch_handler = {
        let mh = miss_doc_hits.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let mh = mh.clone();
            async move {
                match cik.as_str() {
                    "4000001" => (
                        AxumStatus::OK,
                        br#"<notificationOfRemoval><exchange><entityName>Nasdaq Stock Market LLC</entityName></exchange><issuer><cik>0004000001</cik><entityName>Okdel Inc</entityName></issuer><descriptionClassSecurity>Common Stock</descriptionClassSecurity></notificationOfRemoval>"#.to_vec(),
                    ),
                    "4000002" => {
                        mh.fetch_add(1, Ordering::SeqCst);
                        (AxumStatus::NOT_FOUND, Vec::new())
                    }
                    "4000003" => (AxumStatus::TOO_MANY_REQUESTS, Vec::new()),
                    _ => (AxumStatus::NOT_FOUND, Vec::new()),
                }
            }
        }
    };

    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
    let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
    let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 2,
        doc_budget: 10,
        historical_doc_budget: 10,
    };

    // Run 1: Phase A bulk succeeds -> Phase B CIK 404 isolated -> Phase C OKDEL succeeds,
    // MISSD 404 isolated, THROT 429 aborts cleanly while preserving ALL earlier work!
    let err = sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts)
        .await
        .expect_err("429 on THROT must propagate as error after saving progress");
    assert!(err.to_string().contains("429"), "unexpected error: {err:#}");
    assert_eq!(bulk_hits.load(Ordering::SeqCst), 1);
    assert_eq!(miss_doc_hits.load(Ordering::SeqCst), 1);

    // Verify OKDEL was STILL applied to identity-map despite the later 429!
    let map = store.load().unwrap();
    let okdel = map.records().iter().find(|r| r.symbol == "OKDEL").unwrap();
    assert_eq!(okdel.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(okdel.grade, AttributionGrade::FinalProven);
    assert_eq!(okdel.valid_to, Some(NaiveDate::from_ymd_opt(2024, 7, 13).unwrap()));
    assert_eq!(
        okdel.valid_to_basis,
        Some(super::super::identity_map::ValidToBasis::Form25Rule10d)
    );

    // Verify SecSubmissionsState persisted bulk_imported_at_utc, isolated both 404s,
    // and kept THROT in pending_candidates for retry after cooldown!
    let saved = SecSubmissionsState::load_or_default(&coords::identity_dir(root));
    assert!(saved.bulk_imported_at_utc.is_some());
    assert!(saved.cik_synced_at.contains_key("0004000004"));
    assert!(saved.is_inspected("0004000002", "0001354457-24-000202"));
    assert_eq!(saved.pending_candidates.len(), 1);
    assert_eq!(saved.pending_candidates[0].cik, "0004000003");

    server.abort();
}

#[test]
fn bt125_apply_sec_filings_preserves_same_company_verified_and_blocks_transferred_delisting() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));

    // Record 1: SameCompanyVerified (valid_from: None) must NOT be overwritten by a later uplisting 8-A12B.
    let mut verified_rec =
        IdentityRecord::new("UPLS", "NAS", Some("0005000001"), None, None, 1).unwrap();
    verified_rec.validity_basis = ValidityBasis::SameCompanyVerified;
    verified_rec.grade = AttributionGrade::FinalProven;
    verified_rec.valid_from = None;
    verified_rec.evidence_urls = vec!["https://example.invalid/upls-verified".into()];

    // Record 2: Transferred issuer actively observed on NAS must NOT be delisted by an old NYS Form 25.
    let mut xfer_rec =
        IdentityRecord::new("XFER", "NYS", Some("0005000002"), None, None, 1).unwrap();
    xfer_rec.observed_exchange = Some("NAS".into());

    let mut map = store.load().unwrap();
    map.push_record(verified_rec);
    map.push_record(xfer_rec);
    map.bump_revision().unwrap();
    store.publish(&map).unwrap();

    let summary = store
        .apply_sec_filings(&[
            SecFilingLifecycleEvidence {
                cik: "0005000001".into(),
                symbol: Some("UPLS".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: Some(NaiveDate::from_ymd_opt(2025, 4, 15).unwrap()),
                valid_to: None,
                form: FilingForm::EightA12B,
                evidence_url: "https://example.invalid/upls-8a12b.htm".into(),
            },
            SecFilingLifecycleEvidence {
                cik: "0005000002".into(),
                symbol: Some("XFER".into()),
                series_id: None,
                exchange: Some("NYS".into()),
                valid_from: None,
                valid_to: Some(NaiveDate::from_ymd_opt(2024, 9, 10).unwrap()),
                form: FilingForm::TwentyFiveNse,
                evidence_url: "https://example.invalid/xfer-nys-25nse.xml".into(),
            },
        ])
        .unwrap();
    assert_eq!(summary.promoted, 0);
    assert!(!summary.changed);

    let after = store.load().unwrap();
    let upls = after.records().iter().find(|r| r.symbol == "UPLS").unwrap();
    assert_eq!(upls.validity_basis, ValidityBasis::SameCompanyVerified);
    assert_eq!(upls.valid_from, None);
    assert_eq!(
        upls.evidence_urls,
        vec!["https://example.invalid/upls-verified".to_owned()]
    );

    let xfer = after.records().iter().find(|r| r.symbol == "XFER").unwrap();
    assert_eq!(xfer.valid_to, None);
    assert!(xfer.evidence_urls.is_empty());
}

fn write_snapshot_fixture(
    directory: &Path,
    exchange_rows: &[(&str, &str, &str)],
    funds: &[(u64, &str, &str, &str)],
) {
    let (exchange, funds) = listing_fixture(exchange_rows, funds);
    let snapshot = json!({
        "company_tickers_exchange.json": exchange,
        "company_tickers_mf.json": funds,
    });
    std::fs::write(
        directory.join(SNAPSHOT_NAME),
        serde_json::to_vec(&snapshot).unwrap(),
    )
    .unwrap();
}

fn write_snapshot_for_active_listings(directory: &Path, rows: &[(&str, &str, &str)]) {
    write_snapshot_fixture(directory, rows, DEFAULT_FUNDS);
}

fn form25_submission_json(cik_date_pairs: &[(NaiveDate, &str, &str)]) -> Value {
    // Each tuple: (filing_date, accession_number, primary_document).
    let mut forms = Vec::new();
    let mut dates = Vec::new();
    let mut accessions = Vec::new();
    let mut docs = Vec::new();
    let mut descs = Vec::new();
    for (date, acc, doc) in cik_date_pairs {
        forms.push("25-NSE");
        dates.push(date.format("%Y-%m-%d").to_string());
        accessions.push(*acc);
        docs.push(*doc);
        descs.push("");
    }
    json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": forms,
            "filingDate": dates,
            "accessionNumber": accessions,
            "primaryDocument": docs,
            "primaryDocDescription": descs
        }}
    })
}

fn form25_xml_payload(cik: &str, exchange: &str, desc: &str) -> Vec<u8> {
    format!(
        r#"<notificationOfRemoval><exchange><entityName>{exchange}</entityName></exchange><issuer><cik>{cik}</cik><entityName>Example Corp</entityName></issuer><descriptionClassSecurity>{desc}</descriptionClassSecurity><ruleProvision>17 CFR 240.12d2-2(b)</ruleProvision></notificationOfRemoval>"#
    )
    .into_bytes()
}

#[test]
fn bt155_active_national_exchange_label_protects_all_current_us_venues_and_only_otc_is_none() {
    for (raw, expected) in [
        (Some("Nasdaq"), Some("NAS")),
        (Some("NasdaqCM"), Some("NAS")),
        (Some("NasdaqGM"), Some("NAS")),
        (Some("NasdaqGS"), Some("NAS")),
        (Some("NYSE"), Some("NYS")),
        (Some("NYSE American"), Some("AMS")),
        (Some("AMEX"), Some("AMS")),
        (Some("NYSE MKT"), Some("AMS")),
        (Some("NYSE Arca"), Some("AMS")),
        (Some("ARCA"), Some("AMS")),
        (Some("CBOE"), Some("CBOE")),
        (Some("Cboe BZX"), Some("CBOE")),
        (Some("BATS"), Some("CBOE")),
        (Some("BATS BZX"), Some("CBOE")),
        (Some("TXSE"), Some("TXSE")),
        (Some("IEX"), Some("IEX")),
        (Some("IEXG"), Some("IEX")),
        (Some("MEMX"), Some("MEMX")),
        (Some("OTC"), None),
        (Some("OTCQB"), None),
        (Some("OTCQX"), None),
        (Some("OTCMK"), None),
        (Some("Pink"), None),
        (Some(""), None),
        (None, None),
    ] {
        assert_eq!(active_national_exchange_label(raw), expected, "raw={raw:?}");
    }
    // Identity-map storage mapping stays NAS/NYS/AMS only.
    assert_eq!(mapped_exchange(Some("CBOE")), None);
    assert_eq!(mapped_exchange(Some("NasdaqGM")), None);
    assert_eq!(mapped_exchange(Some("Nasdaq")), Some("NAS"));
}

#[test]
fn bt155_active_national_exchange_label_fails_closed_for_unknown_venues_but_excludes_otc_family() {
    for raw in [
        Some(""),
        Some("   "),
        None,
        Some("OTC"),
        Some("OTCQB"),
        Some("OTCQX"),
        Some("OTCMK"),
        Some("OTCMKTS"),
        Some("OTCBB"),
        Some("OTC Pink"),
        Some("Pink"),
        Some("Pink Sheets"),
        Some("GREY"),
        Some("Grey Market"),
        Some("gray"),
        Some("OTC Markets"),
    ] {
        assert_eq!(
            active_national_exchange_label(raw),
            None,
            "OTC/blank label must be inactive: raw={raw:?}"
        );
    }
    for raw in [
        Some("MIAX"),
        Some("LTSE"),
        Some("Cboe EDGX"),
        Some("New National Exchange"),
    ] {
        assert_eq!(
            active_national_exchange_label(raw),
            Some("OTHER_ACTIVE"),
            "unknown non-OTC venue must fail closed active: raw={raw:?}"
        );
    }
}

#[tokio::test]
async fn bt155_active_national_exchanges_protect_cboe_txse_and_otc_transfer_delists() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    write_snapshot_for_active_listings(
        &identity_dir,
        &[
            ("CBOT", "0006000001", "CBOE"),
            ("TXSE", "0006000002", "TXSE"),
            ("OTCX", "0006000003", "OTC"),
        ],
    );
    for (sym, cik) in [
        ("CBOT", "0006000001"),
        ("TXSE", "0006000002"),
        ("OTCX", "0006000003"),
    ] {
        store
            .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
            .unwrap();
    }

    let old_date = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
    let zip_bytes = Arc::new(build_test_zip(&[
        (
            "CIK0006000001.json",
            &serde_json::to_vec(&form25_submission_json(&[(
                old_date,
                "0001354457-24-000001",
                "primary_doc.xml",
            )]))
            .unwrap(),
        ),
        (
            "CIK0006000002.json",
            &serde_json::to_vec(&form25_submission_json(&[(
                old_date,
                "0001354457-24-000002",
                "primary_doc.xml",
            )]))
            .unwrap(),
        ),
        (
            "CIK0006000003.json",
            &serde_json::to_vec(&form25_submission_json(&[(
                old_date,
                "0001354457-24-000003",
                "primary_doc.xml",
            )]))
            .unwrap(),
        ),
    ]));
    let archive_hits = Arc::new(AtomicUsize::new(0));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let sub_handler = || async {
        (
            AxumStatus::OK,
            serde_json::to_vec(
                &json!({"filings":{"recent":{"form":[],"filingDate":[],"accessionNumber":[],"primaryDocument":[]}}}),
            )
            .unwrap(),
        )
    };
    let arch_handler = {
        let hits = archive_hits.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                match cik.as_str() {
                    "6000001" => (
                        AxumStatus::OK,
                        form25_xml_payload("0006000001", "Cboe BZX", "Common Stock"),
                    ),
                    "6000002" => (
                        AxumStatus::OK,
                        form25_xml_payload("0006000002", "TXSE", "Common Stock"),
                    ),
                    "6000003" => (
                        AxumStatus::OK,
                        form25_xml_payload("0006000003", "Nasdaq Stock Market LLC", "Common Stock"),
                    ),
                    _ => (AxumStatus::NOT_FOUND, Vec::new()),
                }
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.form25_pre_rejected_local, 2);
    assert_eq!(report.form25_pre_rejected_active_listing, 2);
    assert_eq!(report.form25_pre_rejected_exchange_transfer, 0);
    assert_eq!(report.form25_pre_rejected_unknown_cik, 0);
    // Local pre-rejections stay out of the HTTP evaluation rejection counters.
    assert_eq!(report.form25_rejected_active_listing, 0);
    assert_eq!(report.form25_rejected_exchange_transfer, 0);
    assert_eq!(
        report.form25_rejected_other,
        report.form25_rejected_active_listing
            + report.form25_rejected_exchange_transfer
            + report.form25_rejected_multi_series_unmatched
            + report.form25_rejected_multi_class_unmatched
            + report.form25_rejected_unmapped_exchange
            + report.form25_rejected_invalid_xml
            + report.form25_rejected_cik_mismatch
    );
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.documents_inspected, 1);
    assert_eq!(archive_hits.load(Ordering::SeqCst), 1, "protected CBOE/TXSE must not be fetched");
    assert_eq!(report.apply.promoted, 1);

    let map = store.load().unwrap();
    let cbot = map.records().iter().find(|r| r.symbol == "CBOT").unwrap();
    assert_eq!(cbot.valid_to, None, "CBOE listing must stay active");
    let txse = map.records().iter().find(|r| r.symbol == "TXSE").unwrap();
    assert_eq!(txse.valid_to, None, "TXSE listing must stay active");
    let otcx = map.records().iter().find(|r| r.symbol == "OTCX").unwrap();
    assert_eq!(otcx.valid_to, Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()));
    assert_eq!(otcx.validity_basis, ValidityBasis::SecFilingProven);
    server.abort();
}

#[tokio::test]
async fn bt155_phase_c_prefilter_defers_recent_active_and_preserves_doc_budget_for_real_delistings() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    let today = Utc::now().date_naive();
    let recent_date = today - chrono::Duration::days(5);
    let old_date = today - chrono::Duration::days(40);
    let older_date = today - chrono::Duration::days(50);

    let mut snapshot_rows: Vec<(String, String, String)> = Vec::new();
    for i in 0..50u32 {
        let sym = format!("PR{i:03}");
        let cik = format!("{:010}", 7_000_000 + i);
        snapshot_rows.push((sym, cik, "Nasdaq".into()));
    }
    // 50 old pre-rejected currently-listed targets + 2 real delistings + 1 recent active deferral.
    snapshot_rows.push(("DEFER".into(), "0007000100".into(), "Nasdaq".into()));
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..50u32 {
        let sym = format!("PR{i:03}");
        let cik = format!("{:010}", 7_000_000 + i);
        let acc = format!("0001354457-24-{:06}", i);
        store
            .register(IdentityRecord::new(&sym, "NAS", Some(&cik), None, None, 1).unwrap())
            .unwrap();
        let sub = form25_submission_json(&[(old_date, &acc, "primary_doc.xml")]);
        entries.push((format!("CIK{cik}.json"), serde_json::to_vec(&sub).unwrap()));
    }
    for (sym, cik, date, idx) in [
        ("ACTV1", "0007000101", older_date, 101u32),
        ("ACTV2", "0007000102", older_date, 102u32),
    ] {
        let acc = format!("0001354457-24-{idx:06}");
        store
            .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
            .unwrap();
        let sub = form25_submission_json(&[(date, &acc, "primary_doc.xml")]);
        entries.push((format!("CIK{cik}.json"), serde_json::to_vec(&sub).unwrap()));
    }
    {
        let cik = "0007000100";
        let acc = "0001354457-24-000100";
        store
            .register(IdentityRecord::new("DEFER", "NAS", Some(cik), None, None, 1).unwrap())
            .unwrap();
        let sub = form25_submission_json(&[(recent_date, acc, "primary_doc.xml")]);
        entries.push((format!("CIK{cik}.json"), serde_json::to_vec(&sub).unwrap()));
    }
    let snapshot_refs: Vec<(&str, &str, &str)> = snapshot_rows
        .iter()
        .map(|(s, c, e)| (s.as_str(), c.as_str(), e.as_str()))
        .collect();
    write_snapshot_for_active_listings(&identity_dir, &snapshot_refs);

    let zip_entries: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let zip_bytes = Arc::new(build_test_zip(&zip_entries));
    let archive_hits = Arc::new(AtomicUsize::new(0));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let sub_handler = || async {
        (
            AxumStatus::OK,
            serde_json::to_vec(
                &json!({"filings":{"recent":{"form":[],"filingDate":[],"accessionNumber":[],"primaryDocument":[]}}}),
            )
            .unwrap(),
        )
    };
    let arch_handler = {
        let hits = archive_hits.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                // Any pre-rejected PR* CIK must never reach the archive endpoint.
                let normalized = format!("{cik:0>10}");
                (
                    AxumStatus::OK,
                    form25_xml_payload(&normalized, "Nasdaq Stock Market LLC", "Common Stock"),
                )
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 3,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts.clone(),
    )
    .await
    .unwrap();
    assert_eq!(report.form25_pre_rejected_local, 50);
    assert_eq!(report.form25_pre_rejected_active_listing, 50);
    assert_eq!(report.form25_pre_rejected_exchange_transfer, 0);
    assert_eq!(report.form25_pre_rejected_unknown_cik, 0);
    assert_eq!(report.form25_rejected_active_listing, 0);
    assert_eq!(report.form25_rejected_other, 0);
    assert_eq!(report.form25_deferred_recent_active, 1);
    assert_eq!(report.documents_inspected, 2, "only the two real delistings fetched");
    assert_eq!(report.form25_verified, 2);
    assert_eq!(archive_hits.load(Ordering::SeqCst), 2);
    assert_eq!(report.apply.promoted, 2);

    let map = store.load().unwrap();
    for sym in ["ACTV1", "ACTV2"] {
        let rec = map.records().iter().find(|r| r.symbol == sym).unwrap();
        assert_eq!(rec.valid_to, Some(older_date + chrono::Duration::days(10)));
        assert_eq!(rec.valid_from, None);
        assert_eq!(rec.validity_basis, ValidityBasis::SecFilingProven);
    }
    for i in 0..50u32 {
        let sym = format!("PR{i:03}");
        let rec = map.records().iter().find(|r| r.symbol == sym).unwrap();
        assert_eq!(rec.valid_to, None, "{sym} must remain actively listed");
    }
    let defer = map.records().iter().find(|r| r.symbol == "DEFER").unwrap();
    assert_eq!(defer.valid_to, None, "recent active Form 25 deferred one run");
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(!saved.is_inspected("0007000100", "0001354457-24-000100"));
    assert_eq!(saved.pending_candidates.len(), 1);
    assert_eq!(saved.pending_candidates[0].cik, "0007000100");

    // Snapshot now drops the recently-delisted issuer: deferred candidate confirms next run.
    let snapshot_rows2: Vec<(&str, &str, &str)> = snapshot_rows[..50]
        .iter()
        .map(|(s, c, e)| (s.as_str(), c.as_str(), e.as_str()))
        .collect();
    write_snapshot_for_active_listings(&identity_dir, &snapshot_rows2);
    let report2 = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report2.form25_deferred_recent_active, 0);
    assert_eq!(report2.documents_inspected, 1);
    assert_eq!(report2.form25_verified, 1);
    assert_eq!(archive_hits.load(Ordering::SeqCst), 3);
    let map2 = store.load().unwrap();
    let defer2 = map2.records().iter().find(|r| r.symbol == "DEFER").unwrap();
    assert_eq!(
        defer2.valid_to,
        Some(recent_date + chrono::Duration::days(10))
    );
    assert_eq!(defer2.valid_from, None);
    server.abort();
}

#[tokio::test]
async fn bt155_m1_corrupt_bulk_zip_is_not_cached_and_next_run_recovers() {
    use axum::http::StatusCode as AxumStatus;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("BULK", "NAS", Some("0008100001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let valid_zip = build_test_zip(&[(
        "CIK0008100001.json",
        &serde_json::to_vec(&form25_submission_json(&[])).unwrap(),
    )]);
    let body = Arc::new(Mutex::new(b"not a zip".to_vec()));
    let zip_handler = {
        let body = body.clone();
        move || {
            let bytes = body.lock().unwrap().clone();
            async move { (AxumStatus::OK, bytes) }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route(
            "/archives/:cik/:acc/:doc",
            get(|| async { (AxumStatus::NOT_FOUND, Vec::new()) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
    let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
    let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 0,
        historical_doc_budget: 10,
    };

    let err =
        sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts.clone())
            .await
            .expect_err("corrupt bulk ZIP must fail the scan");
    assert!(format!("{err:#}").contains("ZIP"), "{err:#}");
    let cache_path = identity_dir.join(SUBMISSIONS_BULK_CACHE_NAME);
    assert!(
        !cache_path.exists(),
        "corrupt archive must never be installed as the cache"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&identity_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    assert!(SecSubmissionsState::load_or_default(&identity_dir)
        .bulk_imported_at_utc
        .is_none());

    *body.lock().unwrap() = valid_zip.clone();
    let report = sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts)
        .await
        .unwrap();
    assert!(report.bulk_imported);
    assert!(!report.bulk_reused_local_cache);
    assert_eq!(report.bulk_ciks_indexed, 1);
    assert_eq!(std::fs::read(&cache_path).unwrap(), valid_zip);
    assert_eq!(
        std::fs::metadata(&cache_path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert!(SecSubmissionsState::load_or_default(&identity_dir)
        .bulk_imported_at_utc
        .is_some());
    server.abort();
}

#[tokio::test]
async fn bt155_m1_minor2_reuses_fresh_bulk_cache_without_http_and_records_cache_mtime() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("CACH", "NAS", Some("0008200001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let cached_zip = build_test_zip(&[(
        "CIK0008200001.json",
        &serde_json::to_vec(&form25_submission_json(&[])).unwrap(),
    )]);
    let cache_path = identity_dir.join(SUBMISSIONS_BULK_CACHE_NAME);
    std::fs::write(&cache_path, &cached_zip).unwrap();
    let cache_mtime =
        DateTime::<Utc>::from_timestamp(Utc::now().timestamp() - 5 * 86_400, 0).unwrap();
    let cache_mtime_std =
        std::time::UNIX_EPOCH + Duration::from_secs(cache_mtime.timestamp() as u64);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&cache_path)
        .unwrap()
        .set_modified(cache_mtime_std)
        .unwrap();

    let hits = Arc::new(AtomicUsize::new(0));
    let bulk_handler = {
        let hits = hits.clone();
        move || {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let sub_handler = {
        let hits = hits.clone();
        move |axum::extract::Path(_): axum::extract::Path<String>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let arch_handler = {
        let hits = hits.clone();
        move |axum::extract::Path((_cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(bulk_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
    let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
    let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 25,
        historical_doc_budget: 10,
    };

    let report = sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts)
        .await
        .unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 0, "fresh cache must not use HTTP");
    assert!(report.bulk_reused_local_cache);
    assert!(!report.bulk_imported);
    assert_eq!(report.bulk_ciks_indexed, 1);
    assert_eq!(std::fs::read(&cache_path).unwrap(), cached_zip);
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert_eq!(saved.bulk_imported_at_utc, Some(cache_mtime));
    assert!(cache_mtime < Utc::now() - chrono::Duration::days(4));
    assert_eq!(saved.cik_synced_at.get("0008200001"), Some(&cache_mtime));
    server.abort();
}

#[tokio::test]
async fn bt155_m1_corrupt_fresh_cache_is_deleted_and_redownloaded() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("FRSC", "NAS", Some("0008300001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    // Fresh corrupt cache must be deleted, not stuck for 30 days.
    let cache_path = identity_dir.join(SUBMISSIONS_BULK_CACHE_NAME);
    std::fs::write(&cache_path, b"not a zip").unwrap();
    let mut stale = SecSubmissionsState::load_or_default(&identity_dir);
    stale.bulk_imported_at_utc = Some(Utc::now() - chrono::Duration::days(40));
    stale.save(&identity_dir, None).unwrap();

    let valid_zip = build_test_zip(&[(
        "CIK0008300001.json",
        &serde_json::to_vec(&form25_submission_json(&[])).unwrap(),
    )]);
    let bulk_hits = Arc::new(AtomicUsize::new(0));
    let zip_handler = {
        let hits = bulk_hits.clone();
        let body = valid_zip.clone();
        move || {
            let hits = hits.clone();
            let body = body.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::OK, body)
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route(
            "/archives/:cik/:acc/:doc",
            get(|| async { (AxumStatus::NOT_FOUND, Vec::new()) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 0,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(bulk_hits.load(Ordering::SeqCst), 1);
    assert!(report.bulk_imported);
    assert!(!report.bulk_reused_local_cache);
    assert_eq!(std::fs::read(&cache_path).unwrap(), valid_zip);
    server.abort();
}

#[tokio::test]
async fn bt155_minor7_missing_or_corrupt_snapshot_fails_closed_before_http_or_map_write() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("SAFE", "NAS", Some("0008400001"), None, None, 1).unwrap(),
        )
        .unwrap();
    let map_before = std::fs::read(identity_dir.join("identity-map.json")).unwrap();

    let hits = Arc::new(AtomicUsize::new(0));
    let bulk_handler = {
        let hits = hits.clone();
        move || {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let sub_handler = {
        let hits = hits.clone();
        move |axum::extract::Path(_): axum::extract::Path<String>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let arch_handler = {
        let hits = hits.clone();
        move |axum::extract::Path((_cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(bulk_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
    let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
    let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 1,
        doc_budget: 1,
        historical_doc_budget: 10,
    };

    let missing = sync_submissions_and_apply_from(
        &temp.0,
        &bulk_url,
        &subs_base,
        &arch_base,
        opts.clone(),
    )
    .await
    .expect_err("missing snapshot must fail closed");
    assert!(
        format!("{missing:#}")
            .contains("SEC ticker snapshot unavailable; refusing fail-open Form 25 evaluation"),
        "{missing:#}"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(
        std::fs::read(identity_dir.join("identity-map.json")).unwrap(),
        map_before
    );

    std::fs::write(identity_dir.join(SNAPSHOT_NAME), b"{not valid json").unwrap();
    let corrupt =
        sync_submissions_and_apply_from(&temp.0, &bulk_url, &subs_base, &arch_base, opts)
            .await
            .expect_err("corrupt snapshot must fail closed");
    assert!(
        format!("{corrupt:#}")
            .contains("SEC ticker snapshot unavailable; refusing fail-open Form 25 evaluation"),
        "{corrupt:#}"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(
        std::fs::read(identity_dir.join("identity-map.json")).unwrap(),
        map_before
    );
    assert!(!identity_dir.join(SUBMISSIONS_BULK_CACHE_NAME).exists());
    server.abort();
}

#[tokio::test]
async fn bt155_minor3_mixed_records_recent_active_defers_without_marking_inspected() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    let cik = "0008400001";
    store
        .register(
            IdentityRecord::new(
                "MIXF",
                "NAS",
                Some(cik),
                Some("S000084001"),
                Some("C000084001"),
                1,
            )
            .unwrap(),
        )
        .unwrap();
    store
        .register(IdentityRecord::new("MIXN", "NAS", Some(cik), None, None, 1).unwrap())
        .unwrap();
    write_snapshot_fixture(
        &identity_dir,
        &[],
        &[(8_400_001, "S000084001", "C000084001", "MIXF")],
    );

    let today = Utc::now().date_naive();
    let filing_date = today - chrono::Duration::days(5);
    let listing_date = today - chrono::Duration::days(10);
    let form_acc = "0001354457-26-000001";
    let cert_acc = "0001354457-26-000002";
    let submission = json!({
        "entityType": "operating",
        "filings": {"recent": {
            "form": ["25-NSE", "CERT"],
            "filingDate": [
                filing_date.format("%Y-%m-%d").to_string(),
                listing_date.format("%Y-%m-%d").to_string()
            ],
            "accessionNumber": [form_acc, cert_acc],
            "primaryDocument": ["primary_doc.xml", "cert.htm"],
            "primaryDocDescription": ["", ""]
        }}
    });
    let zip_bytes = Arc::new(build_test_zip(&[(
        "CIK0008400001.json",
        &serde_json::to_vec(&submission).unwrap(),
    )]));
    let archive_hits = Arc::new(AtomicUsize::new(0));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let arch_handler = {
        let hits = archive_hits.clone();
        move |axum::extract::Path((_cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::OK, form25_xml_payload("0008400001", "Nasdaq Stock Market LLC", "Common Stock"))
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 0,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.form25_deferred_recent_active, 1);
    assert_eq!(report.form25_pre_rejected_local, 0);
    assert_eq!(report.form25_pre_rejected_active_listing, 0);
    assert_eq!(report.form25_pre_rejected_exchange_transfer, 0);
    assert_eq!(report.documents_inspected, 0);
    assert_eq!(archive_hits.load(Ordering::SeqCst), 0);
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(!saved.is_inspected(cik, form_acc));
    assert!(saved
        .pending_candidates
        .iter()
        .any(|cand| cand.accession_number == form_acc));
    server.abort();
}

#[tokio::test]
async fn bt155_minor4_unknown_cik_form25_is_pre_rejected_without_http_budget() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("KNOW", "NAS", Some("0008500001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let unknown_cik = "0008599999";
    let unknown_acc = "0001354457-24-000001";
    let known_cik = "0008500001";
    let known_acc = "0001354457-24-000002";
    let state_in = SecSubmissionsState {
        schema_version: 1,
        bulk_imported_at_utc: Some(Utc::now()),
        historical_bulk_scanned_at_utc: Some(Utc::now()),
        historical_ixbrl_scanned_at_utc: Some(Utc::now()),
        inspected_accessions: BTreeSet::new(),
        cik_synced_at: BTreeMap::new(),
        pending_candidates: vec![
            SubmissionFilingCandidate {
                cik: unknown_cik.into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 6, 1).unwrap(),
                accession_number: unknown_acc.into(),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            },
            SubmissionFilingCandidate {
                cik: known_cik.into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
                accession_number: known_acc.into(),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            },
        ],
        latest_listing_filing_date: BTreeMap::new(),
        investment_ciks: BTreeSet::new(),
        historical_cik_meta: BTreeMap::new(),
        ..SecSubmissionsState::default()
    };
    state_in.save(&identity_dir, None).unwrap();

    let bulk_hits = Arc::new(AtomicUsize::new(0));
    let sub_hits = Arc::new(AtomicUsize::new(0));
    let archive_hits = Arc::new(AtomicUsize::new(0));
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let bulk_handler = {
        let hits = bulk_hits.clone();
        move || {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let sub_handler = {
        let hits = sub_hits.clone();
        move |axum::extract::Path(_): axum::extract::Path<String>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::OK, b"{}".to_vec())
            }
        }
    };
    let arch_handler = {
        let hits = archive_hits.clone();
        let invoked = invoked.clone();
        move |axum::extract::Path((cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            let invoked = invoked.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                invoked.lock().unwrap().push(cik);
                (
                    AxumStatus::OK,
                    form25_xml_payload("0008500001", "Nasdaq Stock Market LLC", "Common Stock"),
                )
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(bulk_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 1,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.form25_pre_rejected_local, 1);
    assert_eq!(report.form25_pre_rejected_unknown_cik, 1);
    assert_eq!(report.form25_pre_rejected_active_listing, 0);
    assert_eq!(report.form25_pre_rejected_exchange_transfer, 0);
    // The unknown newest candidate did not consume the single-document budget.
    assert_eq!(report.documents_inspected, 1);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.form25_rejected_other, 0);
    assert_eq!(report.form25_rejected_non_equity, 0);
    assert_eq!(
        report.form25_rejected_other,
        report.form25_rejected_active_listing
            + report.form25_rejected_exchange_transfer
            + report.form25_rejected_multi_series_unmatched
            + report.form25_rejected_multi_class_unmatched
            + report.form25_rejected_unmapped_exchange
            + report.form25_rejected_invalid_xml
            + report.form25_rejected_cik_mismatch
    );
    assert_eq!(bulk_hits.load(Ordering::SeqCst), 0);
    assert_eq!(sub_hits.load(Ordering::SeqCst), 0);
    assert_eq!(archive_hits.load(Ordering::SeqCst), 1);
    assert_eq!(*invoked.lock().unwrap(), vec!["8500001".to_owned()]);
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(saved.is_inspected(unknown_cik, unknown_acc));
    assert!(saved.is_inspected(known_cik, known_acc));
    assert!(saved.pending_candidates.is_empty());
    let map = store.load().unwrap();
    let know = map.records().iter().find(|r| r.symbol == "KNOW").unwrap();
    assert_eq!(
        know.valid_to,
        Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap())
    );
    assert_eq!(know.validity_basis, ValidityBasis::SecFilingProven);
    server.abort();
}

#[tokio::test]
async fn bt155_minor6_spax_like_multi_series_trust_prefilter_delists_only_inactive_series() {
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    let cik = "0008600001";
    let mut funds: Vec<(u64, String, String, String)> = Vec::new();
    for i in 0..49u32 {
        let sym = format!("SPX{:02}", i + 1);
        let series = format!("S{:09}", 86_001 + i);
        let class = format!("C{:09}", 86_001 + i);
        store
            .register(
                IdentityRecord::new(&sym, "NAS", Some(cik), Some(&series), Some(&class), 1)
                    .unwrap(),
            )
            .unwrap();
        if i < 48 {
            funds.push((8_600_001, series, class, sym));
        }
    }
    let fund_refs: Vec<(u64, &str, &str, &str)> = funds
        .iter()
        .map(|(cik, series, class, sym)| (*cik, series.as_str(), class.as_str(), sym.as_str()))
        .collect();
    write_snapshot_fixture(&identity_dir, &[], &fund_refs);

    let zip_bytes = Arc::new(build_test_zip(&[(
        "CIK0008600001.json",
        &serde_json::to_vec(&form25_submission_json(&[(
            NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            "0001354457-24-000001",
            "primary_doc.xml",
        )]))
        .unwrap(),
    )]));
    let archive_hits = Arc::new(AtomicUsize::new(0));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let arch_handler = {
        let hits = archive_hits.clone();
        move |axum::extract::Path((_cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (
                    AxumStatus::OK,
                    form25_xml_payload(
                        "0008600001",
                        "Nasdaq Stock Market LLC",
                        "Common Stock (SPX49)",
                    ),
                )
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.form25_pre_rejected_local, 0);
    assert_eq!(report.form25_deferred_recent_active, 0);
    assert_eq!(report.documents_inspected, 1);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.form25_rejected_active_listing, 48);
    assert_eq!(report.form25_rejected_other, 48);
    assert_eq!(
        report.form25_rejected_other,
        report.form25_rejected_active_listing
            + report.form25_rejected_exchange_transfer
            + report.form25_rejected_multi_series_unmatched
            + report.form25_rejected_multi_class_unmatched
            + report.form25_rejected_unmapped_exchange
            + report.form25_rejected_invalid_xml
            + report.form25_rejected_cik_mismatch
    );
    assert_eq!(archive_hits.load(Ordering::SeqCst), 1);
    assert_eq!(report.apply.promoted, 1);
    let map = store.load().unwrap();
    let delisted = map.records().iter().find(|r| r.symbol == "SPX49").unwrap();
    assert_eq!(
        delisted.valid_to,
        Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap())
    );
    assert_eq!(delisted.validity_basis, ValidityBasis::SecFilingProven);
    for i in 0..48u32 {
        let sym = format!("SPX{:02}", i + 1);
        let active = map.records().iter().find(|r| r.symbol == sym).unwrap();
        assert_eq!(active.valid_to, None, "{sym} must stay protected");
    }
    server.abort();
}

#[test]
fn bt155_minor6_v1_state_json_file_load_preserves_inspected_and_pending() {
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let v1_state = json!({
        "schema_version": 1,
        "bulk_imported_at_utc": "2026-12-01T00:00:00Z",
        "inspected_accessions": [
            "0001111111:0001111111-24-000001",
            "0002222222-24-000002"
        ],
        "cik_synced_at": {"0001111111": "2026-12-01T00:00:00Z"},
        "pending_candidates": [{
            "cik": "0003333333",
            "form": "25-NSE",
            "filing_date": "2024-05-01",
            "accession_number": "0003333333-24-000003",
            "primary_document": "primary_doc.xml",
            "primary_doc_description": ""
        }],
        "latest_listing_filing_date": {"0001111111": "2024-01-02"},
        "investment_ciks": []
    });
    std::fs::write(
        identity_dir.join(SUBMISSIONS_STATE_NAME),
        serde_json::to_vec(&v1_state).unwrap(),
    )
    .unwrap();

    let loaded = SecSubmissionsState::load_or_default(&identity_dir);
    assert_eq!(loaded.schema_version, 1);
    assert!(loaded.is_inspected("0001111111", "0001111111-24-000001"));
    assert!(loaded.is_inspected("0002222222", "0002222222-24-000002"));
    assert_eq!(loaded.inspected_accessions.len(), 2);
    assert_eq!(loaded.pending_candidates.len(), 1);
    let pending = &loaded.pending_candidates[0];
    assert_eq!(pending.cik, "0003333333");
    assert_eq!(pending.form, "25-NSE");
    assert_eq!(
        pending.filing_date,
        NaiveDate::from_ymd_opt(2024, 5, 1).unwrap()
    );
    assert_eq!(pending.accession_number, "0003333333-24-000003");
    assert_eq!(pending.primary_document, "primary_doc.xml");
    assert_eq!(
        loaded.bulk_imported_at_utc,
        Some("2026-12-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap())
    );
    assert_eq!(
        loaded.latest_listing_filing_date.get("0001111111"),
        Some(&NaiveDate::from_ymd_opt(2024, 1, 2).unwrap())
    );
    assert_eq!(loaded.cik_synced_at.len(), 1);
}

fn bt155_stage2_submissions_json(
    entity_type: &str,
    tickers: &[&str],
    exchanges: &[&str],
    rows: &[(&str, &str, &str, &str)],
) -> Value {
    let mut forms = Vec::new();
    let mut dates = Vec::new();
    let mut accessions = Vec::new();
    let mut docs = Vec::new();
    let mut descs = Vec::new();
    for (form, date, acc, doc) in rows {
        forms.push(*form);
        dates.push(*date);
        accessions.push(*acc);
        docs.push(*doc);
        descs.push("");
    }
    json!({
        "entityType": entity_type,
        "tickers": tickers,
        "exchanges": exchanges,
        "filings": {"recent": {
            "form": forms,
            "filingDate": dates,
            "accessionNumber": accessions,
            "primaryDocument": docs,
            "primaryDocDescription": descs
        }}
    })
}

#[tokio::test]
async fn bt155_stage2_b1a_otc_ticker_rejected_and_xml_explicit_tickers_adopted() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidToBasis};
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("CURR", "NAS", Some("0009000001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let target_sub = bt155_stage2_submissions_json("operating", &["CURR"], &["NASDAQ"], &[]);
    let otc_unlabeled = bt155_stage2_submissions_json(
        "operating",
        &["BBBYQ"],
        &["OTC"],
        &[("25-NSE", "2022-04-15", "0001354457-22-000011", "xslF25X02/primary_doc.xml")],
    );
    let otc_explicit_label = bt155_stage2_submissions_json(
        "operating",
        &["BBBYQ"],
        &["OTC"],
        &[("25-NSE", "2022-04-15", "0001354457-22-000012", "xslF25X02/primary_doc.xml")],
    );
    let non_otc_explicit = bt155_stage2_submissions_json(
        "operating",
        &["SIVB", "SIVBP"],
        &["NASDAQ", "NASDAQ"],
        &[("25-NSE", "2023-03-15", "0001354457-23-000013", "xslF25X02/primary_doc.xml")],
    );
    let zip_bytes = Arc::new(build_test_zip(&[
        ("CIK0009000001.json", &serde_json::to_vec(&target_sub).unwrap()),
        ("CIK0009000011.json", &serde_json::to_vec(&otc_unlabeled).unwrap()),
        ("CIK0009000012.json", &serde_json::to_vec(&otc_explicit_label).unwrap()),
        ("CIK0009000013.json", &serde_json::to_vec(&non_otc_explicit).unwrap()),
    ]));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let arch_handler = {
        let invoked = invoked.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let invoked = invoked.clone();
            async move {
                invoked.lock().unwrap().push(cik.clone());
                let body = match cik.as_str() {
                    // OTC ticker BBBYQ is not an exchange listing; XML text has no ticker.
                    "9000011" => form25_xml_payload(
                        "0009000011",
                        "Nasdaq Stock Market LLC",
                        "Common Stock, $0.01 par value",
                    ),
                    // Explicit Ticker label in the Form 25 text is the only proof.
                    "9000012" => form25_xml_payload(
                        "0009000012",
                        "Nasdaq Stock Market LLC",
                        "Common Stock (Ticker: BBBY)",
                    ),
                    "9000013" => form25_xml_payload(
                        "0009000013",
                        "Nasdaq Stock Market LLC",
                        "Common Stock (SIVB)",
                    ),
                    _ => Vec::new(),
                };
                (AxumStatus::OK, body)
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.bulk_historical_ciks_indexed, 3);
    assert_eq!(report.documents_inspected, 3);
    assert_eq!(report.historical_form25_verified, 2);
    assert_eq!(report.form25_rejected_historical_ticker_unavailable, 1);
    assert_eq!(report.form25_rejected_other, 1);
    assert_eq!(report.apply.historical_added, 2);
    assert_eq!(report.apply.historical_skipped_overlap, 0);
    let order = invoked.lock().unwrap().clone();
    assert_eq!(order.len(), 3);

    let map = store.load().unwrap();
    assert!(
        !map.records().iter().any(|r| r.symbol == "BBBYQ"),
        "OTC ticker BBBYQ must never be recorded as a historical listing"
    );
    let bbby = map
        .records()
        .iter()
        .find(|r| r.symbol == "BBBY")
        .expect("explicit Ticker label must register BBBY");
    assert_eq!(bbby.cik.as_deref(), Some("0009000012"));
    assert_eq!(bbby.exchange, "NAS");
    assert_eq!(bbby.valid_from, None);
    assert_eq!(bbby.valid_to, Some(NaiveDate::from_ymd_opt(2022, 4, 25).unwrap()));
    assert_eq!(bbby.valid_to_basis, Some(ValidToBasis::Form25Rule10d));
    assert_eq!(bbby.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(bbby.grade, AttributionGrade::FinalProven);

    let sivb = map
        .records()
        .iter()
        .find(|r| r.symbol == "SIVB")
        .expect("non-OTC exchange + explicit XML ticker must register SIVB");
    assert_eq!(sivb.cik.as_deref(), Some("0009000013"));
    assert_eq!(sivb.exchange, "NAS");
    assert_eq!(sivb.valid_from, None);
    assert_eq!(sivb.valid_to, Some(NaiveDate::from_ymd_opt(2023, 3, 25).unwrap()));
    assert!(!map.records().iter().any(|r| r.symbol == "SIVBP"));
    assert!(
        !map.records().iter().any(|r| r.cik.as_deref() == Some("0009000011")),
        "unlabeled OTC CIK must fail closed with no historical record"
    );

    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(
        saved.historical_cik_meta.is_empty(),
        "historical meta for completed CIKs is pruned after Phase C"
    );
    server.abort();
}

#[tokio::test]
async fn bt155_stage2_b2_m3_phase_c_priority_and_historical_sub_budget() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("EXF0", "NAS", Some("0009100001"), None, None, 1).unwrap(),
        )
        .unwrap();
    store
        .register(
            IdentityRecord::new("CRTA", "NAS", Some("0009100002"), None, None, 1).unwrap(),
        )
        .unwrap();
    let mut conflicted =
        IdentityRecord::new("CRTB", "NAS", Some("0009100003"), None, None, 1).unwrap();
    conflicted.conflict_state = ConflictState::OverlappingAliasConflict;
    store.register(conflicted).unwrap();
    store
        .register(
            IdentityRecord::new("CRTC", "NAS", Some("0009100004"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let mut entries: Vec<(String, Vec<u8>)> = vec![
        (
            "CIK0009100001.json".into(),
            serde_json::to_vec(&bt155_stage2_submissions_json(
                "operating",
                &["EXF0"],
                &["NASDAQ"],
                &[("25-NSE", "2024-05-01", "0001354457-24-000001", "primary_doc.xml")],
            ))
            .unwrap(),
        ),
        (
            "CIK0009100002.json".into(),
            serde_json::to_vec(&bt155_stage2_submissions_json(
                "operating",
                &["CRTA"],
                &["NASDAQ"],
                &[("CERT", "2020-01-01", "0009100002-20-000002", "cert.htm")],
            ))
            .unwrap(),
        ),
        (
            "CIK0009100003.json".into(),
            serde_json::to_vec(&bt155_stage2_submissions_json(
                "operating",
                &["CRTB"],
                &["NASDAQ"],
                &[("8-A12B", "2023-01-01", "0009100003-23-000003", "8a.htm")],
            ))
            .unwrap(),
        ),
        (
            "CIK0009100004.json".into(),
            serde_json::to_vec(&bt155_stage2_submissions_json(
                "operating",
                &["CRTC"],
                &["NASDAQ"],
                &[("CERT", "2022-01-01", "0009100004-22-000004", "cert.htm")],
            ))
            .unwrap(),
        ),
    ];
    let mut archives: HashMap<String, Vec<u8>> = HashMap::new();
    archives.insert(
        "9100001".into(),
        form25_xml_payload("0009100001", "Nasdaq Stock Market LLC", "Common Stock"),
    );
    archives.insert("9100002".into(), b"Common Stock".to_vec());
    archives.insert("9100003".into(), b"Common Stock".to_vec());
    archives.insert("9100004".into(), b"Common Stock".to_vec());
    for index in 1..=20u32 {
        let symbol = format!("HIS{index:02}");
        let cik = format!("{:010}", 9_200_000 + index as u64);
        let date = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap() + chrono::Duration::days(index as i64);
        let acc = format!("0001354457-24-{:06}", 100 + index);
        let summary = bt155_stage2_submissions_json(
            "operating",
            &[symbol.as_str()],
            &["NASDAQ"],
            &[("25-NSE", &date.format("%Y-%m-%d").to_string(), &acc, "primary_doc.xml")],
        );
        entries.push((format!("CIK{cik}.json"), serde_json::to_vec(&summary).unwrap()));
        let cik_path = format!("{}", 9_200_000 + index as u64);
        archives.insert(
            cik_path,
            form25_xml_payload(
                &cik,
                "Nasdaq Stock Market LLC",
                &format!("Common Stock (Ticker: {symbol})"),
            ),
        );
    }
    let entries_refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let zip_bytes = Arc::new(build_test_zip(&entries_refs));
    let archives = Arc::new(archives);
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let arch_handler = {
        let archives = archives.clone();
        let invoked = invoked.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let archives = archives.clone();
            let invoked = invoked.clone();
            async move {
                invoked.lock().unwrap().push(cik.clone());
                match archives.get(&cik) {
                    Some(bytes) => (AxumStatus::OK, bytes.clone()),
                    None => (AxumStatus::NOT_FOUND, Vec::new()),
                }
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 15,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.documents_inspected, 15);
    assert_eq!(report.historical_form25_verified, 11);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.apply.historical_added, 11);
    let order = invoked.lock().unwrap().clone();
    assert_eq!(order.len(), 15);
    assert_eq!(
        &order[..2],
        &["9100001".to_owned(), "9100003".to_owned()],
        "Tier 0 existing Form 25 first, then conflicted CERT/8-A12B"
    );
    let expected_reserved: Vec<String> = (11..=20)
        .rev()
        .map(|index| format!("{}", 9_200_000 + index as u64))
        .collect();
    assert_eq!(
        &order[2..12],
        expected_reserved.as_slice(),
        "Tier 2 reserved sub-budget (10) runs newest-first ahead of non-conflicted CERT/8-A12B"
    );
    assert_eq!(
        &order[12..14],
        &["9100002".to_owned(), "9100004".to_owned()],
        "non-conflicted CERT/8-A12B runs oldest-first"
    );
    assert_eq!(
        order[14], "9200010",
        "unused Tier 1 budget rolls over to Tier 2 (HIS10)"
    );
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert_eq!(saved.pending_candidates.len(), 9);
    assert!(saved
        .pending_candidates
        .iter()
        .all(|cand| cand.cik.starts_with("00092000")));
    let map = store.load().unwrap();
    assert!(map.records().iter().any(|r| r.symbol == "HIS20"));
    assert!(map.records().iter().any(|r| r.symbol == "HIS10"));
    assert!(!map.records().iter().any(|r| r.symbol == "HIS01"));
    server.abort();
}

#[tokio::test]
async fn bt155_stage2_m2_corrupt_non_target_entry_is_isolated_and_counted() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::Arc;

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("KEEP", "NAS", Some("0009400001"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let target_sub = bt155_stage2_submissions_json("operating", &["KEEP"], &["NASDAQ"], &[]);
    let good_hist = bt155_stage2_submissions_json(
        "operating",
        &["M2OK"],
        &["NASDAQ"],
        &[("25-NSE", "2020-02-01", "0001354457-20-000003", "primary_doc.xml")],
    );
    let corrupt = br#"{"form":["25"]"#;
    let zip_bytes = Arc::new(build_test_zip(&[
        ("CIK0009400001.json", &serde_json::to_vec(&target_sub).unwrap()),
        ("CIK0009400002.json", corrupt),
        ("CIK0009400003.json", &serde_json::to_vec(&good_hist).unwrap()),
    ]));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let arch_handler = {
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| async move {
            match cik.as_str() {
                "9400003" => (
                    AxumStatus::OK,
                    form25_xml_payload(
                        "0009400003",
                        "Nasdaq Stock Market LLC",
                        "Common Stock (M2OK)",
                    ),
                ),
                _ => (AxumStatus::NOT_FOUND, Vec::new()),
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(report.bulk_historical_entries_skipped_error, 1);
    assert_eq!(report.bulk_ciks_indexed, 1);
    assert_eq!(report.bulk_historical_ciks_indexed, 1);
    assert_eq!(report.documents_inspected, 1);
    assert_eq!(report.historical_form25_verified, 1);
    assert_eq!(report.apply.historical_added, 1);
    let map = store.load().unwrap();
    assert!(map.records().iter().any(|r| r.symbol == "M2OK"));
    assert!(map.records().iter().any(|r| r.symbol == "KEEP"));
    server.abort();
}

#[test]
fn bt155_stage2_minor4_prunes_completed_historical_meta_and_keeps_pending() {
    let mut state = SecSubmissionsState::default();
    let summary = |cik: &str, ticker: &str, exchange: &str| sec_filings::CikSubmissionsSummary {
        cik: cik.into(),
        is_investment_company: false,
        latest_listing_filing_date: None,
        candidates: Vec::new(),
        tickers: vec![ticker.into()],
        exchanges: vec![Some(exchange.into())],
        ixbrl_cover_filings: Vec::new(),
    };
    let done = summary("0009700001", "BBBYQ", "OTC");
    let pending = summary("0009700002", "PEND", "NASDAQ");
    state.merge_historical_meta(&done);
    state.merge_historical_meta(&pending);
    assert_eq!(state.historical_cik_meta.len(), 2);
    assert_eq!(
        state.historical_cik_meta.get("0009700001").unwrap().tickers,
        vec!["BBBYQ".to_owned()]
    );
    assert_eq!(
        state.historical_cik_meta.get("0009700001").unwrap().exchanges,
        vec![Some("OTC".to_owned())]
    );
    let pending_candidate = SubmissionFilingCandidate {
        cik: "0009700002".into(),
        form: "25-NSE".into(),
        filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
        accession_number: "0009700002-24-000001".into(),
        primary_document: "primary_doc.xml".into(),
        primary_doc_description: String::new(),
    };
    state.pending_candidates.push(pending_candidate);
    let target_ciks = HashSet::from(["0009700000".to_owned()]);
    let listing_date = NaiveDate::from_ymd_opt(2023, 1, 2).unwrap();
    for cik in ["0009700000", "0009700001", "0009700002"] {
        state
            .latest_listing_filing_date
            .insert(cik.to_owned(), listing_date);
        state.investment_ciks.insert(cik.to_owned());
    }
    state.prune_historical_cik_meta(&target_ciks);
    assert!(!state.historical_cik_meta.contains_key("0009700001"));
    assert!(state.historical_cik_meta.contains_key("0009700002"));
    assert!(!state.historical_cik_meta.contains_key("0009700000"));
    assert_eq!(
        state.historical_cik_meta.get("0009700002").unwrap().tickers,
        vec!["PEND".to_owned()]
    );
    // Completed historical CIK values are removed from all pruned collections.
    assert!(!state.latest_listing_filing_date.contains_key("0009700001"));
    assert!(!state.investment_ciks.contains("0009700001"));
    // Pending historical CIK values are kept.
    assert_eq!(
        state.latest_listing_filing_date.get("0009700002"),
        Some(&listing_date)
    );
    assert!(state.investment_ciks.contains("0009700002"));
    // Current target CIK values are never pruned.
    assert_eq!(
        state.latest_listing_filing_date.get("0009700000"),
        Some(&listing_date)
    );
    assert!(state.investment_ciks.contains("0009700000"));
}

#[test]
fn bt155_stage2_r3_phase_b_excludes_finalized_form25_delisted_ciks() {
    use super::super::identity_map::AttributionGrade;

    let closed = (
        "DELX".to_owned(),
        "NAS".to_owned(),
        None,
        ConflictState::None,
        AttributionGrade::FinalProven,
        Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()),
    );
    let open = (
        "OPEN".to_owned(),
        "NAS".to_owned(),
        None,
        ConflictState::None,
        AttributionGrade::FinalProven,
        None,
    );
    let provisional = (
        "PROV".to_owned(),
        "NAS".to_owned(),
        None,
        ConflictState::None,
        AttributionGrade::ProvisionalUnverified,
        Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()),
    );
    let conflicted = (
        "CONF".to_owned(),
        "NAS".to_owned(),
        None,
        ConflictState::OverlappingAliasConflict,
        AttributionGrade::FinalProven,
        Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()),
    );
    assert!(cik_is_final_delisted(std::slice::from_ref(&closed)));
    assert!(cik_is_final_delisted(&[closed.clone(), closed.clone()]));
    assert!(!cik_is_final_delisted(&[closed.clone(), open.clone()]));
    assert!(!cik_is_final_delisted(&[open]));
    assert!(!cik_is_final_delisted(&[provisional]));
    assert!(!cik_is_final_delisted(&[conflicted]));
    assert!(!cik_is_final_delisted(&[]));
}

#[tokio::test]
async fn bt167_defect1_tier2_reserved_sub_budget_prevents_tier1_starvation_and_rolls_over() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");

    // Helper running one Phase C sync from pre-seeded state against a loopback archive server.
    async fn run_case(
        t0_ciks: &[&str],
        conflicted_t1_ciks: &[&str],
        normal_t1_ciks: &[&str],
        hist_ciks: &[&str],
        doc_budget: usize,
        historical_doc_budget: usize,
    ) -> (SecSubmissionsSyncReport, Vec<String>, SecSubmissionsState) {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        let mut pending = Vec::new();
        let mut hist_meta = BTreeMap::new();
        let mut archives: HashMap<String, Vec<u8>> = HashMap::new();

        for (i, cik) in t0_ciks.iter().enumerate() {
            let sym = format!("T0S{i}");
            store
                .register(IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("0001354457-24-{:06}", 10 + i),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            });
            let num = cik.parse::<u64>().unwrap().to_string();
            archives.insert(
                num,
                form25_xml_payload(cik, "Nasdaq Stock Market LLC", "Common Stock"),
            );
        }
        for (i, cik) in conflicted_t1_ciks.iter().enumerate() {
            let sym = format!("CF{i}");
            let mut rec = IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap();
            rec.conflict_state = ConflictState::OverlappingAliasConflict;
            store.register(rec).unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "8-A12B".into(),
                filing_date: NaiveDate::from_ymd_opt(2021, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("{cik}-21-{:06}", 10 + i),
                primary_document: "8a.htm".into(),
                primary_doc_description: String::new(),
            });
            archives.insert(cik.parse::<u64>().unwrap().to_string(), b"Common Stock".to_vec());
        }
        for (i, cik) in normal_t1_ciks.iter().enumerate() {
            let sym = format!("T1S{i}");
            store
                .register(IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "8-A12B".into(),
                filing_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("{cik}-20-{:06}", 10 + i),
                primary_document: "8a.htm".into(),
                primary_doc_description: String::new(),
            });
            archives.insert(cik.parse::<u64>().unwrap().to_string(), b"Common Stock".to_vec());
        }
        if t0_ciks.is_empty() && conflicted_t1_ciks.is_empty() && normal_t1_ciks.is_empty() {
            // Keep at least one target CIK in identity-map so sync does not short-circuit.
            store
                .register(
                    IdentityRecord::new("KEEP", "NAS", Some("0009990001"), None, None, 1).unwrap(),
                )
                .unwrap();
        }
        for (i, cik) in hist_ciks.iter().enumerate() {
            let sym = format!("HS{i:02}");
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("0001354457-24-{:06}", 500 + i),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            });
            hist_meta.insert(
                (*cik).to_owned(),
                HistoricalCikMeta {
                    tickers: vec![sym.clone()],
                    exchanges: vec![Some("NASDAQ".into())],
                    is_investment_company: false,
                    latest_listing_filing_date: None,
                    ixbrl_cover_filings: Vec::new(),
                },
            );
            archives.insert(
                cik.parse::<u64>().unwrap().to_string(),
                form25_xml_payload(
                    cik,
                    "Nasdaq Stock Market LLC",
                    &format!("Common Stock (Ticker: {sym})"),
                ),
            );
        }
        write_snapshot_for_active_listings(&identity_dir, &[]);
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            pending_candidates: pending,
            historical_cik_meta: hist_meta,
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let invoked = Arc::new(Mutex::new(Vec::new()));
        let archives = Arc::new(archives);
        let arch_handler = {
            let invoked = invoked.clone();
            let archives = archives.clone();
            move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
                let invoked = invoked.clone();
                let archives = archives.clone();
                async move {
                    invoked.lock().unwrap().push(cik.clone());
                    match archives.get(&cik) {
                        Some(body) => (AxumStatus::OK, body.clone()),
                        None => (AxumStatus::NOT_FOUND, Vec::new()),
                    }
                }
            }
        };
        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route("/archives/:cik/:acc/:doc", get(arch_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget,
            historical_doc_budget,
        };
        let report = sync_submissions_and_apply_from(
            &temp.0,
            &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
            &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
            &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
            opts,
        )
        .await
        .unwrap();
        server.abort();
        let order = invoked.lock().unwrap().clone();
        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        (report, order, saved)
    }

    // Case A (Starvation fix): large non-conflicted Tier 1 backlog must NOT starve Tier 2.
    // doc_budget=6, historical_doc_budget=2 -> 1 Tier 0 + 1 conflicted CERT + 2 Tier 2 + 2 Tier 1.
    let (rep_a, order_a, saved_a) = run_case(
        &["0009510001"],
        &["0009510002"],
        &[
            "0009510011",
            "0009510012",
            "0009510013",
            "0009510014",
            "0009510015",
        ],
        &[
            "0009520001",
            "0009520002",
            "0009520003",
            "0009520004",
            "0009520005",
        ],
        6,
        2,
    )
    .await;
    assert_eq!(rep_a.documents_inspected, 6);
    assert_eq!(rep_a.form25_verified, 1);
    assert_eq!(rep_a.historical_form25_verified, 2);
    assert_eq!(rep_a.apply.historical_added, 2);
    assert_eq!(
        order_a,
        vec![
            "9510001", // Tier 0 existing Form 25
            "9510002", // Conflicted CIK 8-A12B (active protection)
            "9520005", // Tier 2 reserved slot 1 (newest-first)
            "9520004", // Tier 2 reserved slot 2
            "9510011", // Non-conflicted Tier 1 (oldest-first)
            "9510012", // Non-conflicted Tier 1
        ]
    );
    assert_eq!(saved_a.pending_candidates.len(), 6);

    // Case B (Rollover Tier 2 -> Tier 1): only 1 Tier 2 available with reserved=3, budget=4
    // -> 1 Tier 2 + 3 Tier 1 (2 unused Tier 2 slots roll over to Tier 1).
    let (rep_b, order_b, _) = run_case(
        &[],
        &[],
        &["0009530001", "0009530002", "0009530003", "0009530004"],
        &["0009540001"],
        4,
        3,
    )
    .await;
    assert_eq!(rep_b.documents_inspected, 4);
    assert_eq!(rep_b.historical_form25_verified, 1);
    assert_eq!(order_b, vec!["9540001", "9530001", "9530002", "9530003"]);

    // Case C (Rollover Tier 1 -> Tier 2): only 1 Tier 1 available with reserved=2, budget=4
    // -> 2 reserved Tier 2 + 1 Tier 1 + 1 rolled-over Tier 2.
    let (rep_c, order_c, _) = run_case(
        &[],
        &[],
        &["0009550001"],
        &["0009560001", "0009560002", "0009560003", "0009560004"],
        4,
        2,
    )
    .await;
    assert_eq!(rep_c.documents_inspected, 4);
    assert_eq!(rep_c.historical_form25_verified, 3);
    assert_eq!(order_c, vec!["9560004", "9560003", "9550001", "9560002"]);

    // Case D (historical_doc_budget = 0): Tier 2 stays disabled even when Tier 1 is empty.
    let (rep_d, order_d, saved_d) = run_case(
        &[],
        &[],
        &[],
        &["0009570001", "0009570002"],
        4,
        0,
    )
    .await;
    assert_eq!(rep_d.documents_inspected, 0);
    assert_eq!(rep_d.historical_form25_verified, 0);
    assert!(order_d.is_empty());
    assert_eq!(saved_d.pending_candidates.len(), 2);
}

#[tokio::test]
async fn bt167_defect2_and_defect3_phase_c_purges_exchange_self_filings_and_non_xml_zero_http() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("EXST", "NAS", Some("0009600003"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
    let mk = |cik: &str, form: &str, acc: &str, doc: &str| SubmissionFilingCandidate {
        cik: cik.into(),
        form: form.into(),
        filing_date: d,
        accession_number: acc.into(),
        primary_document: doc.into(),
        primary_doc_description: String::new(),
    };
    let pending = vec![
        // Defect 2: 3 exchange self-indexed 25-NSEs already sitting in state.json -> 0 HTTP.
        mk("0000876661", "25-NSE", "0000876661-24-000001", "primary_doc.xml"),
        mk("0001354457", "25-NSE", "0001354457-24-000002", "primary_doc.xml"),
        mk("0001143362", "25-NSE", "0001143362-24-000003", "primary_doc.xml"),
        // Defect 3: 3 non-XML Form 25s (.htm on existing, .paper & .txt on historical) -> 0 HTTP.
        mk("0009600003", "25", "0009600003-24-000004", "form25.htm"),
        mk("0009600010", "25", "9999999997-05-026330", "9999999997-05-026330.paper"),
        mk("0009600011", "25", "0009600011-11-000005", "legacy25.txt"),
        // Zero false positives: real issuer 25-NSE (.xml, submitter != cik) -> fetched!
        mk("0009600001", "25-NSE", "0001354457-24-000006", "primary_doc.xml"),
        // Zero false positives: issuer voluntary Form 25 (.xml, submitter == cik) -> fetched!
        mk("0009600002", "25", "0009600002-24-000007", "primary_doc.xml"),
        // Zero false positives: non-PDF 8-A12B (.htm) is NOT affected by Form 25 non-XML filter!
        mk("0009600003", "8-A12B", "0009600003-20-000008", "form8a.htm"),
    ];
    let mut hist_meta = BTreeMap::new();
    for cik in [
        "0000876661",
        "0001354457",
        "0001143362",
        "0009600010",
        "0009600011",
        "0009600001",
        "0009600002",
    ] {
        hist_meta.insert(cik.to_owned(), HistoricalCikMeta::default());
    }
    let state = SecSubmissionsState {
        schema_version: 2,
        bulk_imported_at_utc: Some(Utc::now()),
        historical_bulk_scanned_at_utc: Some(Utc::now()),
        pending_candidates: pending,
        historical_cik_meta: hist_meta,
        ..SecSubmissionsState::default()
    };
    state.save(&identity_dir, None).unwrap();

    let invoked = Arc::new(Mutex::new(Vec::new()));
    let arch_handler = {
        let invoked = invoked.clone();
        move |AxumPath((cik, _acc, doc)): AxumPath<(String, String, String)>| {
            let invoked = invoked.clone();
            async move {
                invoked.lock().unwrap().push(format!("{cik}/{doc}"));
                let body = match cik.as_str() {
                    "9600001" => form25_xml_payload(
                        "0009600001",
                        "Nasdaq Stock Market LLC",
                        "Common Stock (Ticker: REALN)",
                    ),
                    "9600002" => form25_xml_payload(
                        "0009600002",
                        "New York Stock Exchange LLC",
                        "Common Stock (Ticker: VOLU)",
                    ),
                    "9600003" => b"Common Stock (EXST)".to_vec(),
                    _ => Vec::new(),
                };
                (AxumStatus::OK, body)
            }
        }
    };
    let app = Router::new()
        .route(
            "/bulk/submissions.zip",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: false,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    server.abort();

    assert_eq!(report.form25_pre_rejected_exchange_self_filing, 3);
    assert_eq!(report.form25_pre_rejected_non_xml, 3);
    assert_eq!(report.form25_pre_rejected_local, 6);
    assert_eq!(report.form25_rejected_invalid_xml, 0);
    assert_eq!(report.form25_rejected_cik_mismatch, 0);
    assert_eq!(report.documents_inspected, 3);
    assert_eq!(report.historical_form25_verified, 2);
    assert_eq!(report.apply.historical_added, 2);
    let hits = invoked.lock().unwrap().clone();
    assert_eq!(
        hits,
        vec![
            "9600001/primary_doc.xml",
            "9600002/primary_doc.xml",
            "9600003/form8a.htm",
        ]
    );
    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(saved.pending_candidates.is_empty());
    assert!(
        saved.historical_cik_meta.is_empty(),
        "purged exchange and non-XML CIKs must be pruned from historical_cik_meta"
    );
    let map = store.load().unwrap();
    assert!(map.records().iter().any(|r| r.symbol == "REALN" && r.exchange == "NAS"));
    assert!(map.records().iter().any(|r| r.symbol == "VOLU" && r.exchange == "NYS"));
}

#[tokio::test]
async fn bt167_4a_nyse_arca_maps_to_ams_and_protects_active_arca_listings_while_cboe_unmapped() {
    use super::super::identity_map::{IdentityRecord, ValidityBasis};
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);

    // 1) Multi-series NYSE Arca ETF trust (3 active AMS series + 1 inactive AMS series DELA).
    let trust_cik = "0009700001";
    let mut mf_rows: Vec<(u64, &str, &str, &str)> = Vec::new();
    for (sym, sid, cid, active) in [
        ("ARCA1", "S000097001", "C000097001", true),
        ("ARCA2", "S000097002", "C000097002", true),
        ("ARCA3", "S000097003", "C000097003", true),
        ("DELA", "S000097004", "C000097004", false),
    ] {
        store
            .register(
                IdentityRecord::new(sym, "AMS", Some(trust_cik), Some(sid), Some(cid), 1).unwrap(),
            )
            .unwrap();
        if active {
            mf_rows.push((9_700_001, sid, cid, sym));
        }
    }
    // 2) Active NYSE Arca operating equity ACTA (must NEVER be delisted).
    store
        .register(IdentityRecord::new("ACTA", "AMS", Some("0009700002"), None, None, 1).unwrap())
        .unwrap();
    // 3) Delisted Cboe BZX issuer CBOU (Cboe stays None -> UnmappedExchange).
    store
        .register(IdentityRecord::new("CBOU", "AMS", Some("0009700003"), None, None, 1).unwrap())
        .unwrap();
    write_snapshot_fixture(
        &identity_dir,
        &[("ACTA", "0009700002", "NYSE Arca")],
        &mf_rows,
    );

    let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
    let state = SecSubmissionsState {
        schema_version: 2,
        bulk_imported_at_utc: Some(Utc::now()),
        historical_bulk_scanned_at_utc: Some(Utc::now()),
        investment_ciks: BTreeSet::from([trust_cik.to_owned()]),
        pending_candidates: vec![
            SubmissionFilingCandidate {
                cik: trust_cik.into(),
                form: "25-NSE".into(),
                filing_date: d,
                accession_number: "0001143362-24-000001".into(),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            },
            SubmissionFilingCandidate {
                cik: "0009700002".into(),
                form: "25-NSE".into(),
                filing_date: d,
                accession_number: "0001143362-24-000002".into(),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            },
            SubmissionFilingCandidate {
                cik: "0009700003".into(),
                form: "25-NSE".into(),
                filing_date: d,
                accession_number: "0001417835-24-000003".into(),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            },
        ],
        ..SecSubmissionsState::default()
    };
    state.save(&identity_dir, None).unwrap();

    let invoked = Arc::new(Mutex::new(Vec::new()));
    let arch_handler = {
        let invoked = invoked.clone();
        move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
            let invoked = invoked.clone();
            async move {
                invoked.lock().unwrap().push(cik.clone());
                let body = match cik.as_str() {
                    "9700001" => form25_xml_payload(
                        "0009700001",
                        "NYSE Arca, Inc.",
                        "Tidal Trust I - Delisted Arca ETF (DELA)",
                    ),
                    "9700003" => form25_xml_payload(
                        "0009700003",
                        "Cboe BZX Exchange, Inc.",
                        "Common Stock (CBOU)",
                    ),
                    _ => Vec::new(),
                };
                (AxumStatus::OK, body)
            }
        }
    };
    let app = Router::new()
        .route(
            "/bulk/submissions.zip",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: false,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    server.abort();

    assert_eq!(report.form25_pre_rejected_local, 1);
    assert_eq!(report.form25_pre_rejected_active_listing, 1);
    assert_eq!(report.documents_inspected, 2);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.form25_rejected_active_listing, 3);
    assert_eq!(report.form25_rejected_unmapped_exchange, 1);
    assert_eq!(report.apply.promoted, 1);
    assert_eq!(*invoked.lock().unwrap(), vec!["9700001", "9700003"]);

    let map = store.load().unwrap();
    let dela = map.records().iter().find(|r| r.symbol == "DELA").unwrap();
    assert_eq!(dela.exchange, "AMS");
    assert_eq!(dela.valid_to, Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()));
    assert_eq!(dela.validity_basis, ValidityBasis::SecFilingProven);
    for active_sym in ["ARCA1", "ARCA2", "ARCA3", "ACTA"] {
        let rec = map.records().iter().find(|r| r.symbol == active_sym).unwrap();
        assert_eq!(rec.valid_to, None, "active NYSE Arca listing {active_sym} must stay protected");
    }
    let cbou = map.records().iter().find(|r| r.symbol == "CBOU").unwrap();
    assert_eq!(cbou.valid_to, None, "Cboe BZX must stay unmapped");
}

#[tokio::test]
async fn bt167_m1_m4_404_consumes_doc_budget_and_429_preserves_all_three_queues() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");

    let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
    let mk = |cik: &str, form: &str, days: i64, acc: &str, doc: &str| SubmissionFilingCandidate {
        cik: cik.into(),
        form: form.into(),
        filing_date: d + chrono::Duration::days(days),
        accession_number: acc.into(),
        primary_document: doc.into(),
        primary_doc_description: String::new(),
    };

    // Part 1 (m1): HTTP 404 counts against doc_budget so consecutive missing archives
    // cannot exceed doc_budget=2 (1st=404, 2nd=200 -> 3rd remains pending, 0 HTTP for 3rd).
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        for (sym, cik) in [
            ("F404A", "0009810001"),
            ("F404B", "0009810002"),
            ("F404C", "0009810003"),
        ] {
            store
                .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
        }
        write_snapshot_for_active_listings(&identity_dir, &[]);
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            pending_candidates: vec![
                mk("0009810001", "25-NSE", 3, "0001354457-24-000801", "primary_doc.xml"),
                mk("0009810002", "25-NSE", 2, "0001354457-24-000802", "primary_doc.xml"),
                mk("0009810003", "25-NSE", 1, "0001354457-24-000803", "primary_doc.xml"),
            ],
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let invoked = Arc::new(Mutex::new(Vec::new()));
        let arch_handler = {
            let invoked = invoked.clone();
            move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
                let invoked = invoked.clone();
                async move {
                    invoked.lock().unwrap().push(cik.clone());
                    match cik.as_str() {
                        "9810001" => (AxumStatus::NOT_FOUND, Vec::new()),
                        "9810002" => (
                            AxumStatus::OK,
                            form25_xml_payload("0009810002", "Nasdaq Stock Market LLC", "Common Stock"),
                        ),
                        _ => (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()),
                    }
                }
            }
        };
        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route("/archives/:cik/:acc/:doc", get(arch_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget: 2,
            historical_doc_budget: 2,
        };
        let report = sync_submissions_and_apply_from(
            &temp.0,
            &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
            &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
            &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
            opts,
        )
        .await
        .unwrap();
        server.abort();

        assert_eq!(report.documents_not_found, 1);
        assert_eq!(report.documents_inspected, 1);
        assert_eq!(report.form25_verified, 1);
        assert_eq!(*invoked.lock().unwrap(), vec!["9810001", "9810002"]);
        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        assert_eq!(saved.pending_candidates.len(), 1);
        assert_eq!(saved.pending_candidates[0].cik, "0009810003");
    }

    // Part 2 (m4): Mid-loop HTTP 429 while ALL THREE queues (high_priority, historical,
    // provisional_cert_or_8a) have remaining candidates preserves EVERY candidate and
    // its historical metadata without loss.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        for (sym, cik) in [
            ("HQ1", "0009820001"),
            ("HQ2", "0009820002"),
            ("PQ1", "0009820011"),
            ("PQ2", "0009820012"),
        ] {
            store
                .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
        }
        write_snapshot_for_active_listings(&identity_dir, &[]);
        let mut hist_meta = BTreeMap::new();
        for cik in ["0009820021", "0009820022"] {
            hist_meta.insert(cik.to_owned(), HistoricalCikMeta::default());
        }
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            pending_candidates: vec![
                // high_priority (2 items; first triggers 429)
                mk("0009820001", "25-NSE", 2, "0001354457-24-000901", "primary_doc.xml"),
                mk("0009820002", "25-NSE", 1, "0001354457-24-000902", "primary_doc.xml"),
                // historical (2 items)
                mk("0009820021", "25-NSE", 2, "0001354457-24-000903", "primary_doc.xml"),
                mk("0009820022", "25-NSE", 1, "0001354457-24-000904", "primary_doc.xml"),
                // provisional_cert_or_8a (2 items)
                mk("0009820011", "8-A12B", 1, "0009820011-24-000905", "8a.htm"),
                mk("0009820012", "8-A12B", 2, "0009820012-24-000906", "8a.htm"),
            ],
            historical_cik_meta: hist_meta,
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/archives/:cik/:acc/:doc",
                get(|| async { (AxumStatus::TOO_MANY_REQUESTS, Vec::new()) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget: 10,
            historical_doc_budget: 2,
        };
        let err = sync_submissions_and_apply_from(
            &temp.0,
            &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
            &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
            &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
            opts,
        )
        .await
        .expect_err("429 must propagate after preserving all 3 queues");
        server.abort();
        assert!(err.to_string().contains("429"), "unexpected err: {err:#}");

        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        let saved_ciks: BTreeSet<String> = saved
            .pending_candidates
            .iter()
            .map(|c| c.cik.clone())
            .collect();
        assert_eq!(
            saved_ciks,
            BTreeSet::from([
                "0009820001".to_owned(),
                "0009820002".to_owned(),
                "0009820011".to_owned(),
                "0009820012".to_owned(),
                "0009820021".to_owned(),
                "0009820022".to_owned(),
            ]),
            "all 6 candidates across high/historical/provisional queues must survive 429"
        );
        assert!(saved.historical_cik_meta.contains_key("0009820021"));
        assert!(saved.historical_cik_meta.contains_key("0009820022"));
    }
}

#[tokio::test]
async fn bt155_option_b_conflicted_cert_queue_respects_tier2_reservation_and_rollover() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");

    // Helper running one Phase C sync from pre-seeded state against a loopback archive server.
    async fn run_case(
        t0_ciks: &[&str],
        conflicted_t1_ciks: &[&str],
        normal_t1_ciks: &[&str],
        hist_ciks: &[&str],
        doc_budget: usize,
        historical_doc_budget: usize,
    ) -> (SecSubmissionsSyncReport, Vec<String>, SecSubmissionsState) {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        let mut pending = Vec::new();
        let mut hist_meta = BTreeMap::new();
        let mut archives: HashMap<String, Vec<u8>> = HashMap::new();

        for (i, cik) in t0_ciks.iter().enumerate() {
            let sym = format!("T0S{i}");
            store
                .register(IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("0001354457-24-{:06}", 10 + i),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            });
            let num = cik.parse::<u64>().unwrap().to_string();
            archives.insert(
                num,
                form25_xml_payload(cik, "Nasdaq Stock Market LLC", "Common Stock"),
            );
        }
        for (i, cik) in conflicted_t1_ciks.iter().enumerate() {
            let sym = format!("CF{i}");
            let mut rec = IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap();
            rec.conflict_state = ConflictState::OverlappingAliasConflict;
            store.register(rec).unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "8-A12B".into(),
                filing_date: NaiveDate::from_ymd_opt(2021, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("{cik}-21-{:06}", 10 + i),
                primary_document: "8a.htm".into(),
                primary_doc_description: String::new(),
            });
            archives.insert(cik.parse::<u64>().unwrap().to_string(), b"Common Stock".to_vec());
        }
        for (i, cik) in normal_t1_ciks.iter().enumerate() {
            let sym = format!("T1S{i}");
            store
                .register(IdentityRecord::new(&sym, "NAS", Some(cik), None, None, 1).unwrap())
                .unwrap();
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "8-A12B".into(),
                filing_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("{cik}-20-{:06}", 10 + i),
                primary_document: "8a.htm".into(),
                primary_doc_description: String::new(),
            });
            archives.insert(cik.parse::<u64>().unwrap().to_string(), b"Common Stock".to_vec());
        }
        for (i, cik) in hist_ciks.iter().enumerate() {
            let sym = format!("HS{i:02}");
            pending.push(SubmissionFilingCandidate {
                cik: (*cik).into(),
                form: "25-NSE".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
                    + chrono::Duration::days(i as i64),
                accession_number: format!("0001354457-24-{:06}", 500 + i),
                primary_document: "primary_doc.xml".into(),
                primary_doc_description: String::new(),
            });
            hist_meta.insert(
                (*cik).to_owned(),
                HistoricalCikMeta {
                    tickers: vec![sym.clone()],
                    exchanges: vec![Some("NASDAQ".into())],
                    is_investment_company: false,
                    latest_listing_filing_date: None,
                    ixbrl_cover_filings: Vec::new(),
                },
            );
            archives.insert(
                cik.parse::<u64>().unwrap().to_string(),
                form25_xml_payload(
                    cik,
                    "Nasdaq Stock Market LLC",
                    &format!("Common Stock (Ticker: {sym})"),
                ),
            );
        }
        write_snapshot_for_active_listings(&identity_dir, &[]);
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            pending_candidates: pending,
            historical_cik_meta: hist_meta,
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let invoked = Arc::new(Mutex::new(Vec::new()));
        let archives = Arc::new(archives);
        let arch_handler = {
            let invoked = invoked.clone();
            let archives = archives.clone();
            move |AxumPath((cik, _acc, _doc)): AxumPath<(String, String, String)>| {
                let invoked = invoked.clone();
                let archives = archives.clone();
                async move {
                    invoked.lock().unwrap().push(cik.clone());
                    match archives.get(&cik) {
                        Some(body) => (AxumStatus::OK, body.clone()),
                        None => (AxumStatus::NOT_FOUND, Vec::new()),
                    }
                }
            }
        };
        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route("/archives/:cik/:acc/:doc", get(arch_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget,
            historical_doc_budget,
        };
        let report = sync_submissions_and_apply_from(
            &temp.0,
            &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
            &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
            &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
            opts,
        )
        .await
        .unwrap();
        server.abort();
        let order = invoked.lock().unwrap().clone();
        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        (report, order, saved)
    }

    // (a) Large ConflictedCertOr8a backlog must not starve Tier 2.
    // doc_budget=6, historical_doc_budget=2 -> 1 Tier 0 + 3 Conflicted + 2 Tier 2;
    // 0 non-conflicted Tier 1; 10 remaining candidates preserved.
    let (rep_a, order_a, saved_a) = run_case(
        &["0009510001"],
        &[
            "0009510101",
            "0009510102",
            "0009510103",
            "0009510104",
            "0009510105",
        ],
        &[
            "0009510011",
            "0009510012",
            "0009510013",
            "0009510014",
            "0009510015",
        ],
        &[
            "0009520001",
            "0009520002",
            "0009520003",
            "0009520004",
            "0009520005",
        ],
        6,
        2,
    )
    .await;
    assert_eq!(rep_a.documents_inspected, 6);
    assert_eq!(rep_a.form25_verified, 1);
    assert_eq!(rep_a.historical_form25_verified, 2);
    assert_eq!(
        order_a,
        vec![
            "9510001", // Tier 0 existing Form 25
            "9510101", // Conflicted 8-A12B oldest-first
            "9510102", // Conflicted 8-A12B
            "9510103", // Conflicted 8-A12B (last slot above Tier 2 reservation)
            "9520005", // Tier 2 reserved slot 1 (newest-first)
            "9520004", // Tier 2 reserved slot 2
        ]
    );
    let saved_a_ciks: BTreeSet<String> = saved_a
        .pending_candidates
        .iter()
        .map(|c| c.cik.clone())
        .collect();
    assert_eq!(
        saved_a_ciks,
        BTreeSet::from([
            "0009510104".to_owned(),
            "0009510105".to_owned(),
            "0009520001".to_owned(),
            "0009520002".to_owned(),
            "0009520003".to_owned(),
            "0009510011".to_owned(),
            "0009510012".to_owned(),
            "0009510013".to_owned(),
            "0009510014".to_owned(),
            "0009510015".to_owned(),
        ]),
        "remaining 2 conflicted + 3 Tier 2 + 5 non-conflicted Tier 1 must be preserved"
    );

    // (b) Tier 0 Form 25 has absolute priority over ConflictedCertOr8a and Tier 2.
    // doc_budget=4, historical_doc_budget=2 -> 3 Tier 0 + 1 Tier 2; 0 Conflicted.
    let (rep_b, order_b, saved_b) = run_case(
        &["0009530001", "0009530002", "0009530003"],
        &["0009550001", "0009550002", "0009550003"],
        &[],
        &["0009540001", "0009540002", "0009540003"],
        4,
        2,
    )
    .await;
    assert_eq!(rep_b.documents_inspected, 4);
    assert_eq!(rep_b.form25_verified, 3);
    assert_eq!(rep_b.historical_form25_verified, 1);
    assert_eq!(
        order_b,
        vec![
            "9530003", // Tier 0 newest-first
            "9530002",
            "9530001",
            "9540003", // Tier 2 newest-first (reserved)
        ]
    );
    let saved_b_ciks: BTreeSet<String> = saved_b
        .pending_candidates
        .iter()
        .map(|c| c.cik.clone())
        .collect();
    assert_eq!(
        saved_b_ciks,
        BTreeSet::from([
            "0009550001".to_owned(),
            "0009550002".to_owned(),
            "0009550003".to_owned(),
            "0009540001".to_owned(),
            "0009540002".to_owned(),
        ]),
        "3 conflicted + 2 Tier 2 candidates must remain pending"
    );

    // (c) Unused Tier 2 reservation rolls over to ConflictedCertOr8a ahead of
    // non-conflicted Tier 1. doc_budget=5, historical_doc_budget=3, only 1 Tier 2
    // available -> 4 Conflicted + 1 Tier 2 = 5; 0 non-conflicted Tier 1.
    let (rep_c, order_c, saved_c) = run_case(
        &[],
        &[
            "0009560001",
            "0009560002",
            "0009560003",
            "0009560004",
        ],
        &["0009580001", "0009580002", "0009580003"],
        &["0009570001"],
        5,
        3,
    )
    .await;
    assert_eq!(rep_c.documents_inspected, 5);
    assert_eq!(rep_c.historical_form25_verified, 1);
    assert_eq!(
        order_c,
        vec![
            "9560001", // Conflicted oldest-first
            "9560002",
            "9560003",
            "9560004",
            "9570001", // Only Tier 2 item; unused reservation rolled over to Conflicted
        ]
    );
    let saved_c_ciks: BTreeSet<String> = saved_c
        .pending_candidates
        .iter()
        .map(|c| c.cik.clone())
        .collect();
    assert_eq!(
        saved_c_ciks,
        BTreeSet::from([
            "0009580001".to_owned(),
            "0009580002".to_owned(),
            "0009580003".to_owned(),
        ]),
        "non-conflicted Tier 1 must wait behind ConflictedCertOr8a"
    );
}

#[tokio::test]
async fn bt155_option_b_mid_loop_429_preserves_all_four_queues() {
    use super::super::identity_map::IdentityRecord;
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    for (sym, cik) in [
        ("EQ1", "0009830001"),
        ("EQ2", "0009830002"),
        ("PQ1", "0009830011"),
        ("PQ2", "0009830012"),
    ] {
        store
            .register(IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap())
            .unwrap();
    }
    for (sym, cik) in [("CQ1", "0009830101"), ("CQ2", "0009830102")] {
        let mut rec = IdentityRecord::new(sym, "NAS", Some(cik), None, None, 1).unwrap();
        rec.conflict_state = ConflictState::OverlappingAliasConflict;
        store.register(rec).unwrap();
    }
    write_snapshot_for_active_listings(&identity_dir, &[]);
    let mut hist_meta = BTreeMap::new();
    for cik in ["0009830021", "0009830022"] {
        hist_meta.insert(cik.to_owned(), HistoricalCikMeta::default());
    }
    let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
    let mk = |cik: &str, form: &str, days: i64, acc: &str, doc: &str| SubmissionFilingCandidate {
        cik: cik.into(),
        form: form.into(),
        filing_date: d + chrono::Duration::days(days),
        accession_number: acc.into(),
        primary_document: doc.into(),
        primary_doc_description: String::new(),
    };
    let state = SecSubmissionsState {
        schema_version: 2,
        bulk_imported_at_utc: Some(Utc::now()),
        historical_bulk_scanned_at_utc: Some(Utc::now()),
        pending_candidates: vec![
            // existing_form25 (2 items; first triggers 429)
            mk("0009830001", "25-NSE", 2, "0001354457-24-000951", "primary_doc.xml"),
            mk("0009830002", "25-NSE", 1, "0001354457-24-000952", "primary_doc.xml"),
            // conflicted_cert_or_8a (2 items)
            mk("0009830101", "8-A12B", 2, "0009830101-21-000953", "8a.htm"),
            mk("0009830102", "8-A12B", 1, "0009830102-21-000954", "8a.htm"),
            // historical (2 items)
            mk("0009830021", "25-NSE", 2, "0001354457-24-000955", "primary_doc.xml"),
            mk("0009830022", "25-NSE", 1, "0001354457-24-000956", "primary_doc.xml"),
            // provisional_cert_or_8a (2 items)
            mk("0009830011", "8-A12B", 1, "0009830011-24-000957", "8a.htm"),
            mk("0009830012", "8-A12B", 2, "0009830012-24-000958", "8a.htm"),
        ],
        historical_cik_meta: hist_meta,
        ..SecSubmissionsState::default()
    };
    state.save(&identity_dir, None).unwrap();

    let app = Router::new()
        .route(
            "/bulk/submissions.zip",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
        )
        .route(
            "/archives/:cik/:acc/:doc",
            get(|AxumPath((_cik, _acc, _doc)): AxumPath<(String, String, String)>| async {
                (AxumStatus::TOO_MANY_REQUESTS, Vec::new())
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: false,
        incremental_cik_budget: 0,
        doc_budget: 10,
        historical_doc_budget: 2,
    };
    let err = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .expect_err("429 must propagate after preserving all 4 queues");
    server.abort();
    assert!(err.to_string().contains("429"), "unexpected err: {err:#}");

    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    let saved_ciks: BTreeSet<String> = saved
        .pending_candidates
        .iter()
        .map(|c| c.cik.clone())
        .collect();
    assert_eq!(
        saved_ciks,
        BTreeSet::from([
            "0009830001".to_owned(),
            "0009830002".to_owned(),
            "0009830101".to_owned(),
            "0009830102".to_owned(),
            "0009830021".to_owned(),
            "0009830022".to_owned(),
            "0009830011".to_owned(),
            "0009830012".to_owned(),
        ]),
        "all 8 candidates across existing/conflicted/historical/provisional queues must survive 429"
    );
    assert!(saved.historical_cik_meta.contains_key("0009830021"));
    assert!(saved.historical_cik_meta.contains_key("0009830022"));
}

fn bt155_stage3_ixbrl_html(symbol: &str, exchange: &str, title: &str, cik: &str) -> String {
    format!(
        r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:dei="urn:test:dei"><body><xbrli:context id="c-1"><xbrli:entity><xbrli:identifier scheme="urn:test:cik">{cik}</xbrli:identifier></xbrli:entity></xbrli:context><ix:nonNumeric contextRef="c-1" name="dei:EntityCentralIndexKey">{cik}</ix:nonNumeric><ix:nonNumeric contextRef="c-1" name="dei:TradingSymbol">{symbol}</ix:nonNumeric><ix:nonNumeric contextRef="c-1" name="dei:SecurityExchangeName">{exchange}</ix:nonNumeric><ix:nonNumeric contextRef="c-1" name="dei:Security12bTitle">{title}</ix:nonNumeric></body></html>"#
    )
}

fn bt155_stage3_ixbrl_submissions_json(
    tickers: &[&str],
    exchanges: &[&str],
    rows: &[(&str, &str, &str, &str, bool)],
) -> Value {
    let forms: Vec<&str> = rows.iter().map(|row| row.0).collect();
    let dates: Vec<&str> = rows.iter().map(|row| row.1).collect();
    let accessions: Vec<&str> = rows.iter().map(|row| row.2).collect();
    let docs: Vec<&str> = rows.iter().map(|row| row.3).collect();
    let inline: Vec<u8> = rows.iter().map(|row| if row.4 { 1 } else { 0 }).collect();
    let descriptions: Vec<&str> = vec![""; rows.len()];
    json!({
        "entityType": "operating",
        "tickers": tickers,
        "exchanges": exchanges,
        "filings": {"recent": {
            "form": forms,
            "filingDate": dates,
            "accessionNumber": accessions,
            "primaryDocument": docs,
            "primaryDocDescription": descriptions,
            "isInlineXBRL": inline
        }}
    })
}

#[tokio::test]
async fn bt155_stage3_e2e_ixbrl_cover_registers_otc_migrated_delisting_and_respects_doc_budget() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidToBasis};
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("CURR", "NAS", Some("0009900000"), None, None, 1).unwrap(),
        )
        .unwrap();
    // EXPT is a current target whose Form 25-NSE XML already carries an
    // explicit Ticker label: registers through the target path with 0 iXBRL
    // cover HTTP requests.
    store
        .register(
            IdentityRecord::new("EXPT", "NAS", Some("0009900002"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let target_sub = bt155_stage2_submissions_json("operating", &["CURR"], &["NASDAQ"], &[]);
    let expt_sub = bt155_stage3_ixbrl_submissions_json(
        &["EXPT"],
        &["NASDAQ"],
        &[(
            "25-NSE",
            "2024-02-10",
            "0001354457-24-000102",
            "xslF25X02/primary_doc.xml",
            false,
        )],
    );
    let lesl_sub = bt155_stage3_ixbrl_submissions_json(
        &["LESLQ"],
        &["OTC"],
        &[
            (
                "25-NSE",
                "2024-02-15",
                "0001354457-24-000101",
                "xslF25X02/primary_doc.xml",
                false,
            ),
            (
                "8-K",
                "2023-11-01",
                "0009900001-23-000111",
                "lesl-cover.htm",
                true,
            ),
        ],
    );
    let wrnt_sub = bt155_stage3_ixbrl_submissions_json(
        &["WRNTQ"],
        &["OTC"],
        &[
            (
                "25-NSE",
                "2024-02-05",
                "0001354457-24-000103",
                "xslF25X02/primary_doc.xml",
                false,
            ),
            (
                "8-K",
                "2023-09-01",
                "0009900003-23-000113",
                "wrnt-cover.htm",
                true,
            ),
        ],
    );

    let zip_bytes = Arc::new(build_test_zip(&[
        ("CIK0009900000.json", &serde_json::to_vec(&target_sub).unwrap()),
        ("CIK0009900002.json", &serde_json::to_vec(&expt_sub).unwrap()),
        ("CIK0009900001.json", &serde_json::to_vec(&lesl_sub).unwrap()),
        ("CIK0009900003.json", &serde_json::to_vec(&wrnt_sub).unwrap()),
    ]));
    let mut archives: HashMap<String, Vec<u8>> = HashMap::new();
    archives.insert(
        "9900001/000135445724000101/primary_doc.xml".into(),
        form25_xml_payload("0009900001", "Nasdaq Stock Market LLC", "Common Stock, $0.001 par value"),
    );
    archives.insert(
        "9900001/000990000123000111/lesl-cover.htm".into(),
        bt155_stage3_ixbrl_html("LESL", "NASDAQ", "Common Stock, par value $0.001", "0009900001")
            .into_bytes(),
    );
    archives.insert(
        "9900002/000135445724000102/primary_doc.xml".into(),
        form25_xml_payload("0009900002", "Nasdaq Stock Market LLC", "Common Stock (Ticker: EXPT)"),
    );
    archives.insert(
        "9900002/000990000223000112/expt-cover.htm".into(),
        bt155_stage3_ixbrl_html("EXPT", "NASDAQ", "Common Stock", "0009900002").into_bytes(),
    );
    archives.insert(
        "9900003/000135445724000103/primary_doc.xml".into(),
        form25_xml_payload("0009900003", "Nasdaq Stock Market LLC", "Redeemable Warrants"),
    );
    archives.insert(
        "9900003/000990000323000113/wrnt-cover.htm".into(),
        bt155_stage3_ixbrl_html("WRNT", "NASDAQ", "Common Stock", "0009900003").into_bytes(),
    );
    let archives = Arc::new(archives);
    let visited = Arc::new(Mutex::new(Vec::new()));
    let zip_handler = {
        let z = zip_bytes.clone();
        move || {
            let body = (*z).clone();
            async move { body }
        }
    };
    let arch_handler = {
        let archives = archives.clone();
        let visited = visited.clone();
        move |AxumPath((cik, acc, doc)): AxumPath<(String, String, String)>| {
            let archives = archives.clone();
            let visited = visited.clone();
            async move {
                let path = format!("{cik}/{acc}/{doc}");
                visited.lock().unwrap().push(path.clone());
                match archives.get(&path) {
                    Some(body) => (AxumStatus::OK, body.clone()),
                    None => (AxumStatus::NOT_FOUND, Vec::new()),
                }
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(zip_handler))
        .route(
            "/submissions/:file",
            get(|| async { (AxumStatus::OK, b"{}".to_vec()) }),
        )
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let doc_budget = 10usize;
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();

    let hits = visited.lock().unwrap().clone();
    assert_eq!(
        hits,
        vec![
            "9900002/000135445724000102/primary_doc.xml",
            "9900001/000135445724000101/primary_doc.xml",
            "9900001/000990000123000111/lesl-cover.htm",
            "9900003/000135445724000103/primary_doc.xml",
        ]
    );
    assert!(
        hits.len() <= doc_budget,
        "archive HTTP attempts must stay bounded by doc_budget"
    );
    assert_eq!(hits.len(), 4);
    assert_eq!(report.documents_inspected, 4);
    assert_eq!(report.form25_verified, 1);
    assert_eq!(report.historical_form25_verified, 1);
    assert_eq!(report.historical_ixbrl_cover_inspected, 1);
    assert_eq!(report.historical_ixbrl_verified, 1);
    assert_eq!(report.form25_rejected_non_equity, 1);
    assert_eq!(report.historical_ixbrl_rejected_no_candidate, 0);
    assert_eq!(report.historical_ixbrl_rejected_ambiguous, 0);
    assert_eq!(report.historical_ixbrl_rejected_exchange_mismatch, 0);
    assert_eq!(report.historical_ixbrl_rejected_non_equity, 0);
    assert_eq!(report.historical_ixbrl_rejected_parse_or_cik, 0);
    assert_eq!(report.historical_ixbrl_deferred_budget, 0);
    assert_eq!(report.apply.historical_added, 1);
    assert!(
        hits.iter().all(|path| !path.contains("expt-cover.htm")
            && !path.contains("wrnt-cover.htm")),
        "explicit ticker and non-equity Form 25s must make 0 iXBRL HTTP requests"
    );

    let map = store.load().unwrap();
    let lesl = map
        .records()
        .iter()
        .find(|record| record.symbol == "LESL")
        .expect("iXBRL cover fallback must register LESL");
    assert_eq!(lesl.cik.as_deref(), Some("0009900001"));
    assert_eq!(lesl.exchange, "NAS");
    assert_eq!(lesl.grade, AttributionGrade::FinalProven);
    assert_eq!(lesl.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(lesl.valid_from, None);
    assert_eq!(
        lesl.valid_to,
        Some(NaiveDate::from_ymd_opt(2024, 2, 25).unwrap())
    );
    assert_eq!(lesl.valid_to_basis, Some(ValidToBasis::Form25Rule10d));
    assert!(!map.records().iter().any(|record| record.symbol == "LESLQ"));
    assert!(!map.records().iter().any(|record| record.symbol == "WRNT"));
    assert!(!map.records().iter().any(|record| record.symbol == "WRNTQ"));

    let expt = map
        .records()
        .iter()
        .find(|record| record.symbol == "EXPT")
        .expect("explicit Ticker Form 25-NSE must register EXPT");
    assert_eq!(expt.cik.as_deref(), Some("0009900002"));
    assert_eq!(expt.exchange, "NAS");
    assert_eq!(expt.grade, AttributionGrade::FinalProven);
    assert_eq!(expt.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(
        expt.valid_to,
        Some(NaiveDate::from_ymd_opt(2024, 2, 20).unwrap())
    );
    assert_eq!(expt.valid_to_basis, Some(ValidToBasis::Form25Rule10d));

    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert!(saved.pending_candidates.is_empty());
    assert!(saved.historical_cik_meta.is_empty());
    server.abort();
}

#[tokio::test]
async fn bt155_stage3_ixbrl_budget_deferral_and_mid_ixbrl_429_preserve_candidate_and_queues() {
    use super::super::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};
    use axum::{extract::Path as AxumPath, http::StatusCode as AxumStatus};
    use std::sync::{Arc, Mutex};

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");

    // Part 1: doc_budget=3, historical_doc_budget=3. CIK A consumes 2 slots
    // (Form 25-NSE + iXBRL cover); CIK B consumes slot 3 for Form 25-NSE and
    // defers its iXBRL cover without a 4th HTTP request, uninspected, pending.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        store
            .register(
                IdentityRecord::new("TGT", "NAS", Some("0009910000"), None, None, 1).unwrap(),
            )
            .unwrap();
        write_snapshot_for_active_listings(&identity_dir, &[]);

        let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
        let candidate = |cik: &str, date: NaiveDate, acc: &str| SubmissionFilingCandidate {
            cik: cik.into(),
            form: "25-NSE".into(),
            filing_date: date,
            accession_number: acc.into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let meta = |ticker: &str, cover_acc: &str, cover_doc: &str| HistoricalCikMeta {
            tickers: vec![ticker.into()],
            exchanges: vec![Some("OTC".into())],
            is_investment_company: false,
            latest_listing_filing_date: None,
            ixbrl_cover_filings: vec![sec_filings::IxbrlCoverFiling {
                form: "8-K".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 4, 1).unwrap(),
                accession_number: cover_acc.into(),
                primary_document: cover_doc.into(),
            }],
        };
        let mut hist_meta = BTreeMap::new();
        hist_meta.insert(
            "0009910001".to_owned(),
            meta("AAAQ", "0009910001-24-000201", "a-cover.htm"),
        );
        hist_meta.insert(
            "0009910002".to_owned(),
            meta("BBBQ", "0009910002-24-000202", "b-cover.htm"),
        );
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            historical_ixbrl_scanned_at_utc: Some(Utc::now()),
            pending_candidates: vec![
                candidate("0009910001", d + chrono::Duration::days(1), "0001354457-24-000101"),
                candidate("0009910002", d, "0001354457-24-000102"),
            ],
            historical_cik_meta: hist_meta,
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let invoked = Arc::new(Mutex::new(Vec::new()));
        let arch_handler = {
            let invoked = invoked.clone();
            move |AxumPath((cik, acc, doc)): AxumPath<(String, String, String)>| {
                let invoked = invoked.clone();
                async move {
                    invoked.lock().unwrap().push(format!("{cik}/{acc}/{doc}"));
                    let body = match (cik.as_str(), doc.as_str()) {
                        ("9910001", "primary_doc.xml") => form25_xml_payload(
                            "0009910001",
                            "Nasdaq Stock Market LLC",
                            "Common Stock, $0.001 par value",
                        ),
                        ("9910001", "a-cover.htm") => bt155_stage3_ixbrl_html(
                            "AAA",
                            "NASDAQ",
                            "Common Stock, $0.001",
                            "0009910001",
                        )
                        .into_bytes(),
                        ("9910002", "primary_doc.xml") => form25_xml_payload(
                            "0009910002",
                            "Nasdaq Stock Market LLC",
                            "Common Stock, $0.001 par value",
                        ),
                        ("9910002", "b-cover.htm") => bt155_stage3_ixbrl_html(
                            "BBB",
                            "NASDAQ",
                            "Common Stock, $0.001",
                            "0009910002",
                        )
                        .into_bytes(),
                        _ => return (AxumStatus::NOT_FOUND, Vec::new()),
                    };
                    (AxumStatus::OK, body)
                }
            }
        };
        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route("/archives/:cik/:acc/:doc", get(arch_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let bulk_url = Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap();
        let subs_base = Url::parse(&format!("http://{addr}/submissions/")).unwrap();
        let arch_base = Url::parse(&format!("http://{addr}/archives/")).unwrap();
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget: 3,
            historical_doc_budget: 3,
        };
        let report = sync_submissions_and_apply_from(
            &temp.0,
            &bulk_url,
            &subs_base,
            &arch_base,
            opts.clone(),
        )
        .await
        .unwrap();
        assert_eq!(report.documents_inspected, 3);
        assert_eq!(report.historical_ixbrl_cover_inspected, 1);
        assert_eq!(report.historical_ixbrl_verified, 1);
        assert_eq!(report.historical_ixbrl_deferred_budget, 1);
        assert_eq!(report.apply.historical_added, 1);
        assert_eq!(
            *invoked.lock().unwrap(),
            vec![
                "9910001/000135445724000101/primary_doc.xml".to_owned(),
                "9910001/000991000124000201/a-cover.htm".to_owned(),
                "9910002/000135445724000102/primary_doc.xml".to_owned(),
            ],
            "budget deferral must not issue a 4th archive HTTP request"
        );
        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        assert!(!saved.is_inspected("0009910002", "0001354457-24-000102"));
        assert!(saved
            .pending_candidates
            .iter()
            .any(|cand| cand.cik == "0009910002"));
        assert!(saved.historical_cik_meta.contains_key("0009910002"));
        let map = store.load().unwrap();
        assert!(map.records().iter().any(|r| r.symbol == "AAA"));
        assert!(!map.records().iter().any(|r| r.symbol == "BBB"));

        // Next cycle completes the deferred candidate using its preserved meta.
        let report2 = sync_submissions_and_apply_from(
            &temp.0,
            &bulk_url,
            &subs_base,
            &arch_base,
            opts,
        )
        .await
        .unwrap();
        assert_eq!(report2.documents_inspected, 2);
        assert_eq!(report2.historical_ixbrl_cover_inspected, 1);
        assert_eq!(report2.historical_ixbrl_verified, 1);
        assert_eq!(report2.historical_ixbrl_deferred_budget, 0);
        assert_eq!(report2.apply.historical_added, 1);
        assert_eq!(invoked.lock().unwrap().len(), 5);
        let map2 = store.load().unwrap();
        let bbb = map2
            .records()
            .iter()
            .find(|r| r.symbol == "BBB")
            .expect("deferred candidate must complete next cycle");
        assert_eq!(bbb.cik.as_deref(), Some("0009910002"));
        assert_eq!(bbb.grade, AttributionGrade::FinalProven);
        assert_eq!(bbb.validity_basis, ValidityBasis::SecFilingProven);
        assert_eq!(
            bbb.valid_to,
            Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap())
        );
        let saved2 = SecSubmissionsState::load_or_default(&identity_dir);
        assert!(saved2.is_inspected("0009910002", "0001354457-24-000102"));
        assert!(saved2.pending_candidates.is_empty());
        server.abort();
    }

    // Part 2: mid-iXBRL HTTP 429 leaves the Form 25-NSE candidate uninspected
    // and preserves it plus every remaining queue and historical metadata.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let identity_dir = coords::identity_dir(root);
        let store = IdentityMapStore::new(&identity_dir);
        store
            .register(
                IdentityRecord::new("EQX", "NAS", Some("0009840001"), None, None, 1).unwrap(),
            )
            .unwrap();
        let mut conflicted =
            IdentityRecord::new("CFX", "NAS", Some("0009840101"), None, None, 1).unwrap();
        conflicted.conflict_state = ConflictState::OverlappingAliasConflict;
        store.register(conflicted).unwrap();
        store
            .register(
                IdentityRecord::new("PRX", "NAS", Some("0009840011"), None, None, 1).unwrap(),
            )
            .unwrap();
        write_snapshot_for_active_listings(&identity_dir, &[]);

        let d = NaiveDate::from_ymd_opt(2024, 5, 1).unwrap();
        let mk = |cik: &str, form: &str, date: NaiveDate, acc: &str, doc: &str| {
            SubmissionFilingCandidate {
                cik: cik.into(),
                form: form.into(),
                filing_date: date,
                accession_number: acc.into(),
                primary_document: doc.into(),
                primary_doc_description: String::new(),
            }
        };
        let mut hist_meta = BTreeMap::new();
        for (cik, ticker, cover_acc, cover_doc) in [
            (
                "0009840021",
                "TRGQ",
                "0009840021-24-000901",
                "trg-cover.htm",
            ),
            (
                "0009840022",
                "SECQ",
                "0009840022-24-000902",
                "sec-cover.htm",
            ),
        ] {
            hist_meta.insert(
                cik.to_owned(),
                HistoricalCikMeta {
                    tickers: vec![ticker.into()],
                    exchanges: vec![Some("OTC".into())],
                    is_investment_company: false,
                    latest_listing_filing_date: None,
                    ixbrl_cover_filings: vec![sec_filings::IxbrlCoverFiling {
                        form: "8-K".into(),
                        filing_date: NaiveDate::from_ymd_opt(2024, 4, 1).unwrap(),
                        accession_number: cover_acc.into(),
                        primary_document: cover_doc.into(),
                    }],
                },
            );
        }
        let state = SecSubmissionsState {
            schema_version: 2,
            bulk_imported_at_utc: Some(Utc::now()),
            historical_bulk_scanned_at_utc: Some(Utc::now()),
            historical_ixbrl_scanned_at_utc: Some(Utc::now()),
            pending_candidates: vec![
                mk(
                    "0009840001",
                    "25-NSE",
                    d + chrono::Duration::days(2),
                    "0001354457-24-000951",
                    "primary_doc.xml",
                ),
                mk(
                    "0009840101",
                    "8-A12B",
                    d,
                    "0009840101-21-000952",
                    "8a.htm",
                ),
                mk(
                    "0009840021",
                    "25-NSE",
                    d + chrono::Duration::days(1),
                    "0001354457-24-000961",
                    "primary_doc.xml",
                ),
                mk(
                    "0009840022",
                    "25-NSE",
                    d,
                    "0001354457-24-000962",
                    "primary_doc.xml",
                ),
                mk(
                    "0009840011",
                    "8-A12B",
                    d,
                    "0009840011-21-000957",
                    "8a.htm",
                ),
            ],
            historical_cik_meta: hist_meta,
            ..SecSubmissionsState::default()
        };
        state.save(&identity_dir, None).unwrap();

        let invoked = Arc::new(Mutex::new(Vec::new()));
        let arch_handler = {
            let invoked = invoked.clone();
            move |AxumPath((cik, acc, doc)): AxumPath<(String, String, String)>| {
                let invoked = invoked.clone();
                async move {
                    invoked.lock().unwrap().push(format!("{cik}/{acc}/{doc}"));
                    match (cik.as_str(), doc.as_str()) {
                        ("9840001", "primary_doc.xml") => (
                            AxumStatus::OK,
                            form25_xml_payload(
                                "0009840001",
                                "Nasdaq Stock Market LLC",
                                "Common Stock (EQX)",
                            ),
                        ),
                        ("9840021", "primary_doc.xml") => (
                            AxumStatus::OK,
                            form25_xml_payload(
                                "0009840021",
                                "Nasdaq Stock Market LLC",
                                "Common Stock, $0.001 par value",
                            ),
                        ),
                        ("9840021", "trg-cover.htm") => {
                            (AxumStatus::TOO_MANY_REQUESTS, Vec::new())
                        }
                        ("9840022", "primary_doc.xml") => (
                            AxumStatus::OK,
                            form25_xml_payload(
                                "0009840022",
                                "Nasdaq Stock Market LLC",
                                "Common Stock, $0.001 par value",
                            ),
                        ),
                        ("9840022", "sec-cover.htm") => (
                            AxumStatus::OK,
                            bt155_stage3_ixbrl_html(
                                "SEC",
                                "NASDAQ",
                                "Common Stock, $0.001",
                                "0009840022",
                            )
                            .into_bytes(),
                        ),
                        _ => (AxumStatus::NOT_FOUND, Vec::new()),
                    }
                }
            }
        };
        let app = Router::new()
            .route(
                "/bulk/submissions.zip",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route(
                "/submissions/:file",
                get(|| async { (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new()) }),
            )
            .route("/archives/:cik/:acc/:doc", get(arch_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let opts = SecSubmissionsSyncOptions {
            enable_bulk: false,
            incremental_cik_budget: 0,
            doc_budget: 3,
            historical_doc_budget: 3,
        };
        let err = sync_submissions_and_apply_from(
            &temp.0,
            &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
            &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
            &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
            opts,
        )
        .await
        .expect_err("mid-iXBRL 429 must propagate");
        assert!(err.to_string().contains("429"), "unexpected err: {err:#}");
        assert_eq!(
            *invoked.lock().unwrap(),
            vec![
                "9840001/000135445724000951/primary_doc.xml".to_owned(),
                "9840021/000135445724000961/primary_doc.xml".to_owned(),
                "9840021/000984002124000901/trg-cover.htm".to_owned(),
            ]
        );

        let saved = SecSubmissionsState::load_or_default(&identity_dir);
        assert!(
            !saved.is_inspected("0009840021", "0001354457-24-000961"),
            "mid-iXBRL 429 must not mark the Form 25-NSE candidate inspected"
        );
        let pending_ciks: BTreeSet<String> = saved
            .pending_candidates
            .iter()
            .map(|cand| cand.cik.clone())
            .collect();
        assert_eq!(
            pending_ciks,
            BTreeSet::from([
                "0009840021".to_owned(),
                "0009840022".to_owned(),
                "0009840101".to_owned(),
                "0009840011".to_owned(),
            ]),
            "trigger candidate + remaining conflicted/historical/provisional queues must be preserved"
        );
        assert!(saved.historical_cik_meta.contains_key("0009840021"));
        assert!(saved.historical_cik_meta.contains_key("0009840022"));
        let map = store.load().unwrap();
        let eqx = map.records().iter().find(|r| r.symbol == "EQX").unwrap();
        assert_eq!(
            eqx.valid_to,
            Some(NaiveDate::from_ymd_opt(2024, 5, 13).unwrap())
        );
        assert_eq!(eqx.validity_basis, ValidityBasis::SecFilingProven);
        server.abort();
    }
}

#[tokio::test]
async fn bt155_stage3_local_bulk_cache_rescan_populates_ixbrl_at_zero_http() {
    use super::super::identity_map::IdentityRecord;
    use axum::http::StatusCode as AxumStatus;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let _env = SEC_ENV.lock().await;
    configure_env(Some(TEST_UA));
    env::set_var("SEC_REQUEST_MIN_INTERVAL_SECONDS", "1.0");
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let identity_dir = coords::identity_dir(root);
    let store = IdentityMapStore::new(&identity_dir);
    store
        .register(
            IdentityRecord::new("CURR", "NAS", Some("0009930000"), None, None, 1).unwrap(),
        )
        .unwrap();
    write_snapshot_for_active_listings(&identity_dir, &[]);

    let target_sub = bt155_stage2_submissions_json("operating", &["CURR"], &["NASDAQ"], &[]);
    let hist_sub = bt155_stage3_ixbrl_submissions_json(
        &["LESLQ"],
        &["OTC"],
        &[
            (
                "25-NSE",
                "2024-02-15",
                "0001354457-24-000301",
                "xslF25X02/primary_doc.xml",
                false,
            ),
            (
                "8-K",
                "2023-11-01",
                "0009930001-23-000301",
                "hist-cover.htm",
                true,
            ),
        ],
    );
    let cached_zip = build_test_zip(&[
        ("CIK0009930000.json", &serde_json::to_vec(&target_sub).unwrap()),
        ("CIK0009930001.json", &serde_json::to_vec(&hist_sub).unwrap()),
    ]);
    let cache_path = identity_dir.join(SUBMISSIONS_BULK_CACHE_NAME);
    std::fs::write(&cache_path, &cached_zip).unwrap();
    let cache_mtime =
        DateTime::<Utc>::from_timestamp(Utc::now().timestamp() - 5 * 86_400, 0).unwrap();
    let cache_mtime_std =
        std::time::UNIX_EPOCH + Duration::from_secs(cache_mtime.timestamp() as u64);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&cache_path)
        .unwrap()
        .set_modified(cache_mtime_std)
        .unwrap();

    // Existing schema v2 state already bulk-scanned WITHOUT the iXBRL marker.
    let state = SecSubmissionsState {
        schema_version: 2,
        bulk_imported_at_utc: Some(Utc::now()),
        historical_bulk_scanned_at_utc: Some(Utc::now()),
        historical_ixbrl_scanned_at_utc: None,
        ..SecSubmissionsState::default()
    };
    state.save(&identity_dir, None).unwrap();

    let bulk_hits = Arc::new(AtomicUsize::new(0));
    let sub_hits = Arc::new(AtomicUsize::new(0));
    let arch_hits = Arc::new(AtomicUsize::new(0));
    let bulk_handler = {
        let hits = bulk_hits.clone();
        move || {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let sub_handler = {
        let hits = sub_hits.clone();
        move |axum::extract::Path(_file): axum::extract::Path<String>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let arch_handler = {
        let hits = arch_hits.clone();
        move |axum::extract::Path((_cik, _acc, _doc)): axum::extract::Path<(
            String,
            String,
            String,
        )>| {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (AxumStatus::INTERNAL_SERVER_ERROR, Vec::new())
            }
        }
    };
    let app = Router::new()
        .route("/bulk/submissions.zip", get(bulk_handler))
        .route("/submissions/:file", get(sub_handler))
        .route("/archives/:cik/:acc/:doc", get(arch_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let opts = SecSubmissionsSyncOptions {
        enable_bulk: true,
        incremental_cik_budget: 0,
        doc_budget: 0,
        historical_doc_budget: 10,
    };
    let report = sync_submissions_and_apply_from(
        &temp.0,
        &Url::parse(&format!("http://{addr}/bulk/submissions.zip")).unwrap(),
        &Url::parse(&format!("http://{addr}/submissions/")).unwrap(),
        &Url::parse(&format!("http://{addr}/archives/")).unwrap(),
        opts,
    )
    .await
    .unwrap();
    assert_eq!(bulk_hits.load(Ordering::SeqCst), 0);
    assert_eq!(sub_hits.load(Ordering::SeqCst), 0);
    assert_eq!(arch_hits.load(Ordering::SeqCst), 0);
    assert!(report.bulk_reused_local_cache);
    assert!(!report.bulk_imported);
    assert_eq!(report.bulk_ciks_indexed, 1);
    assert_eq!(report.bulk_historical_ciks_indexed, 1);
    assert_eq!(report.bulk_historical_entries_skipped_error, 0);

    let saved = SecSubmissionsState::load_or_default(&identity_dir);
    assert_eq!(saved.schema_version, 2);
    assert!(saved.historical_ixbrl_scanned_at_utc.is_some());
    assert!(saved
        .pending_candidates
        .iter()
        .any(|cand| cand.cik == "0009930001"));
    let meta = saved
        .historical_cik_meta
        .get("0009930001")
        .expect("historical iXBRL cover metadata must survive zero-doc-budget Phase C");
    assert_eq!(meta.tickers, vec!["LESLQ".to_owned()]);
    assert_eq!(meta.exchanges, vec![Some("OTC".to_owned())]);
    assert_eq!(
        meta.ixbrl_cover_filings,
        vec![sec_filings::IxbrlCoverFiling {
            form: "8-K".into(),
            filing_date: NaiveDate::from_ymd_opt(2023, 11, 1).unwrap(),
            accession_number: "0009930001-23-000301".into(),
            primary_document: "hist-cover.htm".into(),
        }]
    );
    assert_eq!(std::fs::read(&cache_path).unwrap(), cached_zip);
    server.abort();
}

#[test]
fn bt125_otc_row_never_falls_back_to_manifest_and_null_exchange_does_not_spawn_same_cik_phantom() {
    use super::super::identity_map::{AttributionGrade, ValidToBasis};

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    write_universe(
        &temp.0,
        &[
            ("HLSQ", "NAS"),
            ("TWOD", "AMS"),
            ("OTCQ", "NAS"),
            ("PNKX", "NAS"),
            ("AMZE", "NAS"),
            ("CBOT", "NAS"),
            ("TXSE", "NAS"),
            ("NASX", "NAS"),
            ("NYSX", "NYS"),
            ("AMEX", "AMS"),
        ],
    );
    let (mut exchange, funds) = listing_fixture(
        &[
            ("HLSQ", "1739174", "OTC"),
            ("TWOD", "1465740", "OTCQB"),
            ("OTCQ", "1880343", "OTCQX"),
            ("PNKX", "1880344", "Pink"),
            ("CBOT", "6000001", "CBOE"),
            ("TXSE", "6000002", "TXSE"),
            ("NASX", "6000003", "Nasdaq"),
            ("NYSX", "6000004", "NYSE"),
            ("AMEX", "6000005", "NYSE American"),
        ],
        DEFAULT_FUNDS,
    );
    exchange["data"]
        .as_array_mut()
        .unwrap()
        .push(json!([1880345u64, "Amze Corp", "AMZE", null]));
    let snapshot = SecTickerSnapshot { exchange, funds };
    let observations = sec_observations(root, &snapshot).unwrap();

    for dropped in ["HLSQ", "TWOD", "OTCQ", "PNKX"] {
        assert!(
            !observations.iter().any(|obs| obs.symbol == dropped),
            "explicit OTC-family row {dropped} must not fall back to the universe manifest"
        );
    }
    let by_symbol = |symbol: &str| {
        observations
            .iter()
            .find(|obs| obs.symbol == symbol)
            .unwrap_or_else(|| panic!("missing observation for {symbol}"))
    };
    let amze = by_symbol("AMZE");
    assert_eq!(amze.exchange, "NAS");
    assert!(!amze.exchange_from_sec, "null SEC exchange is manifest-only");
    assert_eq!(amze.cik, "0001880345");

    for symbol in ["CBOT", "TXSE", "NASX"] {
        let obs = by_symbol(symbol);
        assert_eq!(obs.exchange, "NAS");
        assert!(obs.exchange_from_sec, "{symbol} must be SEC-confirmed active");
    }
    let nysx = by_symbol("NYSX");
    assert_eq!(nysx.exchange, "NYS");
    assert!(nysx.exchange_from_sec);
    let amex = by_symbol("AMEX");
    assert_eq!(amex.exchange, "AMS");
    assert!(amex.exchange_from_sec);

    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let mut closed = IdentityRecord::new(
        "AMZE",
        "NAS",
        Some("0001880345"),
        None,
        None,
        1,
    )
    .unwrap();
    closed.valid_from = None;
    closed.valid_to = Some(NaiveDate::from_ymd_opt(2025, 6, 10).unwrap());
    closed.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
    closed.validity_basis = ValidityBasis::SecFilingProven;
    closed.grade = AttributionGrade::FinalProven;
    closed.evidence_urls = vec!["https://example.test/amze-form25".into()];
    let closed_key = closed.security_key().clone();
    store.register(closed).unwrap();

    let observed: DateTime<Utc> = "2025-12-01T15:00:00Z".parse().unwrap();
    let amze_observations: Vec<_> = observations
        .iter()
        .filter(|obs| obs.symbol == "AMZE")
        .cloned()
        .collect();
    assert_eq!(amze_observations.len(), 1);
    let outcome = store.reconcile_sec(&amze_observations, observed).unwrap();
    assert_eq!(outcome.summary.added, 0);
    assert_eq!(outcome.summary.conflicted, 0);
    assert!(!outcome.summary.changed);
    let map = store.load().unwrap();
    let amze_rows: Vec<_> = map
        .records()
        .iter()
        .filter(|record| record.symbol == "AMZE")
        .collect();
    assert_eq!(amze_rows.len(), 1);
    assert_eq!(amze_rows[0].security_key(), &closed_key);
    assert_eq!(amze_rows[0].conflict_state, ConflictState::None);

    // Explicit SEC national-exchange confirmation for the same CIK is never
    // silently ignored.
    let outcome = store
        .reconcile_sec(
            &[SecObservation {
                symbol: "AMZE".into(),
                exchange: "NAS".into(),
                cik: "0001880345".into(),
                series_id: None,
                class_id: None,
                exchange_from_sec: true,
            }],
            observed,
        )
        .unwrap();
    assert_eq!(outcome.summary.added, 1);
    assert_eq!(outcome.summary.conflicted, 2);
    let map = store.load().unwrap();
    let amze_rows: Vec<_> = map
        .records()
        .iter()
        .filter(|record| record.symbol == "AMZE")
        .collect();
    assert_eq!(amze_rows.len(), 2);
    assert!(amze_rows
        .iter()
        .all(|record| record.conflict_state == ConflictState::OverlappingAliasConflict));
}

#[test]
fn bt125_retire_same_cik_post_form25_phantoms_heals_self_conflict_and_preserves_cross_cik_etf_and_disk_candles()
{
    use super::super::identity_map::{AttributionGrade, ValidToBasis};

    fn closed_form25(
        symbol: &str,
        exchange: &str,
        cik: &str,
        valid_to: NaiveDate,
    ) -> IdentityRecord {
        let mut record = IdentityRecord::new(symbol, exchange, Some(cik), None, None, 1).unwrap();
        record.valid_from = None;
        record.valid_to = Some(valid_to);
        record.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
        record.validity_basis = ValidityBasis::SecFilingProven;
        record.grade = AttributionGrade::FinalProven;
        record.conflict_state = ConflictState::OverlappingAliasConflict;
        record.evidence_urls = vec![format!("https://example.test/{symbol}-form25")];
        record
    }

    fn phantom(
        symbol: &str,
        exchange: &str,
        cik: Option<&str>,
        series: Option<&str>,
        class: Option<&str>,
        generation: u16,
    ) -> IdentityRecord {
        let mut record =
            IdentityRecord::new(symbol, exchange, cik, series, class, generation).unwrap();
        record.conflict_state = ConflictState::OverlappingAliasConflict;
        record
    }

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    write_universe(
        &temp.0,
        &[
            ("AMZE", "NAS"),
            ("HLSQ", "NAS"),
            ("KEEPC", "NAS"),
            ("MRVX", "NAS"),
            ("NYSX", "NYS"),
        ],
    );
    let store = IdentityMapStore::new(&coords::identity_dir(root));
    let valid_to = NaiveDate::from_ymd_opt(2025, 6, 10).unwrap();
    let keepc_phantom = phantom("KEEPC", "NAS", Some("0001439001"), None, None, 2);
    let keepc_phantom_key = keepc_phantom.security_key().clone();

    let mut map = store.load().unwrap();
    for record in [
        closed_form25("AMZE", "NAS", "0001880343", valid_to),
        phantom("AMZE", "NAS", Some("0001880343"), None, None, 2),
        closed_form25("HLSQ", "NAS", "0001739174", valid_to),
        phantom("HLSQ", "NAS", Some("0001739174"), None, None, 2),
        closed_form25("KEEPC", "NAS", "0001439001", valid_to),
        keepc_phantom,
        closed_form25("NYSX", "NYS", "0001500001", valid_to),
        phantom("NYSX", "NYS", Some("0001500001"), None, None, 2),
        phantom(
            "MRVX",
            "NAS",
            Some("0001000001"),
            Some("S000010001"),
            Some("C000010001"),
            1,
        ),
        phantom(
            "MRVX",
            "NAS",
            Some("0001000002"),
            Some("S000010002"),
            Some("C000010002"),
            1,
        ),
    ] {
        map.push_record(record);
    }
    map.bump_revision().unwrap();
    store.publish(&map).unwrap();

    let keepc_csv = coords::by_id_csv_path(root, "D", &keepc_phantom_key).unwrap();
    crate::backfill_util::create_parent(&keepc_csv).unwrap();
    std::fs::write(&keepc_csv, b"ts,open,high,low,close,volume\n").unwrap();

    let mut fund_rows = DEFAULT_FUNDS.to_vec();
    fund_rows.push((1_000_001, "S000010001", "C000010001", "MRVX"));
    fund_rows.push((1_000_002, "S000010002", "C000010002", "MRVX"));
    let (mut exchange, funds) = listing_fixture(
        &[
            ("HLSQ", "1739174", "OTC"),
            ("KEEPC", "1439001", "OTC"),
            ("MRVX", "1000001", "Nasdaq"),
            ("MRVX", "1000002", "Nasdaq"),
            ("NYSX", "1500001", "NYSE"),
        ],
        &fund_rows,
    );
    exchange["data"]
        .as_array_mut()
        .unwrap()
        .push(json!([1880343u64, "Amze Corp", "AMZE", null]));
    let snapshot = SecTickerSnapshot { exchange, funds };
    let observed: DateTime<Utc> = "2025-12-01T15:00:00Z".parse().unwrap();
    let summary =
        crate::us_ticker_identity::reconcile_sec_snapshot(root, &snapshot, observed).unwrap();
    assert_eq!(summary.retired_same_cik_phantom_conflicts, 2);
    assert_eq!(summary.conflicts_resolved, 2);
    assert!(summary.changed);

    let after = store.load().unwrap();
    let amze: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "AMZE")
        .collect();
    assert_eq!(amze.len(), 1);
    assert_eq!(amze[0].grade, AttributionGrade::FinalProven);
    assert_eq!(amze[0].valid_to, Some(valid_to));
    assert_eq!(amze[0].conflict_state, ConflictState::None);

    let hlsq: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "HLSQ")
        .collect();
    assert_eq!(hlsq.len(), 1);
    assert_eq!(hlsq[0].conflict_state, ConflictState::None);

    let keepc: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "KEEPC")
        .collect();
    assert_eq!(keepc.len(), 2);
    assert!(keepc
        .iter()
        .all(|record| record.conflict_state == ConflictState::OverlappingAliasConflict));

    let nysx: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "NYSX")
        .collect();
    assert_eq!(nysx.len(), 2);
    assert!(nysx
        .iter()
        .all(|record| record.conflict_state == ConflictState::OverlappingAliasConflict));

    let mrvx: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "MRVX")
        .collect();
    assert_eq!(mrvx.len(), 2);
    assert!(mrvx.iter().all(|record| record.series_id.is_some()));
    assert!(mrvx
        .iter()
        .all(|record| record.conflict_state == ConflictState::OverlappingAliasConflict));
}

#[test]
fn bt125_submissions_default_budget_is_100_total_and_60_historical() {
    let opts = SecSubmissionsSyncOptions::default();
    assert_eq!(opts.doc_budget, 100);
    assert_eq!(opts.historical_doc_budget, 60);
    assert_eq!(opts.incremental_cik_budget, 15);
}
