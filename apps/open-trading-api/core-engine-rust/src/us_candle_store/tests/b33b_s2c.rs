use super::*;
use crate::us_ticker_identity::coords;
use crate::us_ticker_identity::tests::TempRoot;

fn bar(day: &str, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Candle {
    let ts = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    Candle::new(ts, open, high, low, close, volume)
}

fn write_manifest(root: &str, entries: &[(&str, &str)]) {
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|(symbol, exchange)| {
            serde_json::json!({
                "symbol": symbol,
                "exchcd": if *exchange == "NYS" { "81" } else { "82" },
                "exchange": exchange,
                "active": true,
                "source": ["test"],
            })
        })
        .collect();
    let path = manifest_path(root);
    crate::backfill_util::create_parent(&path).unwrap();
    std::fs::write(path, serde_json::to_vec(&rows).unwrap()).unwrap();
}

async fn write_with_proof(
    root: &str,
    period: &str,
    symbol: &str,
    bars: &[Candle],
) -> Result<usize> {
    crate::candle_provenance::scope(async {
        let raw = "{\"rsp_cd\":\"00000\",\"g3204OutBlock1\":[]}";
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "19850101".into(),
            request_date_end: "20261231".into(),
            request_hash: crate::candle_csv::sha(b"b33b-s2c-request"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw.into(),
            http_status: 200,
            ..Default::default()
        });
        merge_write(root, period, symbol, bars).await
    })
    .await
}

fn key_for(root: &str, symbol: &str) -> crate::us_ticker_identity::UsSecurityKey {
    let map = crate::us_ticker_identity::IdentityMapStore::new(&coords::identity_dir(root))
        .load()
        .unwrap();
    map.records()
        .iter()
        .find(|record| record.symbol == symbol)
        .unwrap()
        .security_key()
        .clone()
}

#[tokio::test]
async fn b33b_s2c_new_install_round_trip_sckt_and_proof() {
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    write_manifest(root, &[("FOO", "NAS")]);

    // (a) SEC-unset fallback ticker: the writer must issue a provisional record
    // and never place it in the legacy `{symbol}.csv` coordinate.
    write_with_proof(
        root,
        "D",
        "FOO",
        &[
            bar("2026-09-01", 1., 2., 0.5, 1.5, 10.),
            bar("2026-09-02", 2., 3., 1.5, 2.5, 20.),
        ],
    )
    .await
    .unwrap();
    assert!(!temp.0.join("candle-store/us/D/FOO.csv").exists());
    assert_eq!(read_candles(root, "D", "FOO").len(), 2);
    let foo_key = key_for(root, "FOO");
    let foo_path = coords::by_id_csv_path(root, "D", &foo_key).unwrap();
    let foo_rows = crate::candle_csv::read(&foo_path).unwrap();
    assert_eq!(foo_rows.len(), 2);
    let foo_coordinate = crate::candle_wal::coordinate(root, &foo_path).unwrap();
    crate::candle_provenance::verify(root, &foo_coordinate, &foo_rows).unwrap();
    {
        let map = crate::us_ticker_identity::IdentityMapStore::new(&coords::identity_dir(root))
            .load()
            .unwrap();
        let record = map.record(&foo_key).unwrap();
        assert!(record.valid_from.is_none());
        assert!(record.valid_to.is_none());
        assert!(record.first_observed_at.is_some());
        assert_ne!(
            record.first_observed_at.map(|at| at.date_naive()),
            record.valid_from
        );
    }

    // (b) SEC-listed uncontested ticker registered before the write.
    let sec = coords::register_or_observe_symbol(
        root,
        "SECP",
        "NAS",
        Some("0001234567"),
        None,
        None,
        chrono::Utc::now(),
    )
    .unwrap();
    write_with_proof(
        root,
        "D",
        "SECP",
        &[bar("2026-09-01", 5., 6., 4., 5.5, 100.)],
    )
    .await
    .unwrap();
    assert!(coords::by_id_csv_path(root, "D", sec.security_key())
        .unwrap()
        .exists());
    assert!(!temp.0.join("candle-store/us/D/SECP.csv").exists());

    // (c) Reuse-confirmed registry ticker: the pre-lifecycle row is quarantined
    // and the current row is stored.
    write_with_proof(
        root,
        "D",
        "GPRO",
        &[
            bar("2010-01-04", 1., 1., 1., 1., 1.),
            bar("2026-09-01", 9., 10., 8., 9.5, 50.),
        ],
    )
    .await
    .unwrap();
    let gpro = read_range(
        root,
        "D",
        "GPRO",
        Some(bar("2000-01-01", 0., 0., 0., 0., 0.).ts),
        Some(bar("2030-01-01", 0., 0., 0., 0., 0.).ts),
    );
    assert_eq!(gpro.len(), 1);
    assert_eq!(gpro[0].close, 9.5);
    let gpro_all = read_candles(root, "D", "GPRO");
    assert_eq!(gpro_all.len(), 1, "unbounded read must not clip current history");
    assert_eq!(gpro_all[0].close, 9.5);
    assert!(!temp.0.join("candle-store/us/D/GPRO.csv").exists());

    // (d) SCKT keeps TR-1: inside-interval flat V0 is quarantined, the normal
    // trading row and the outside-interval V0 both survive.
    write_with_proof(
        root,
        "D",
        "SCKT",
        &[
            bar("2013-06-03", 3., 3., 3., 3., 0.),
            bar("2013-06-04", 4., 5., 3., 4.5, 100.),
            bar("2016-07-01", 7., 7., 7., 7., 0.),
        ],
    )
    .await
    .unwrap();
    let sckt_rows = read_range(
        root,
        "D",
        "SCKT",
        Some(bar("2000-01-01", 0., 0., 0., 0., 0.).ts),
        Some(bar("2030-01-01", 0., 0., 0., 0., 0.).ts),
    );
    assert_eq!(sckt_rows.len(), 2);
    assert!(sckt_rows.iter().all(|row| row.close != 3.));
    let sckt_all = read_candles(root, "D", "SCKT");
    assert_eq!(sckt_all.len(), 2, "surviving SCKT rows must read back unbounded");
    // Non-trading W label inside the quarantine interval is dropped.
    write_with_proof(
        root,
        "W",
        "SCKT",
        &[bar("2013-06-08", 8., 9., 7., 8.5, 10.)],
    )
    .await
    .unwrap();
    let sckt_key = key_for(root, "SCKT");
    let w_path = coords::by_id_csv_path(root, "W", &sckt_key).unwrap();
    assert!(
        !w_path.exists() || crate::candle_csv::read(&w_path).unwrap().is_empty()
    );
    assert!(!temp.0.join("candle-store/us/W/SCKT.csv").exists());
}

#[tokio::test]
async fn b33b_s2c_paused_by_id_store_does_not_start_or_write() {
    let _serial = crate::test_update_gate::us().await;
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    write_manifest(root, &[("FOO", "NAS")]);
    write_with_proof(root, "D", "FOO", &[bar("2026-09-01", 1., 2., 0.5, 1.5, 10.)])
        .await
        .unwrap();
    let foo_key = key_for(root, "FOO");
    let foo_path = coords::by_id_csv_path(root, "D", &foo_key).unwrap();
    let foo_bytes = std::fs::read(&foo_path).unwrap();
    let map_path = coords::identity_dir(root).join("identity-map.json");
    let map_bytes = std::fs::read(&map_path).unwrap();
    let ledger_path = crate::data_integrity_ledger::series_ledger_path_for_test(root);
    let ledger_bytes = std::fs::read(&ledger_path).ok();
    let update_state = update_state_path(root);
    assert!(!update_state.exists());

    crate::candle_store::collection_gate::control(root, "drain").unwrap();
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.to_string(),
        gateway_internal_url: String::new(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    // Backfill and incremental campaigns share this admission.
    assert!(crate::candle_store::collection_gate::us_campaign(root, None).is_err());
    assert!(crate::candle_store::collection_gate::collector(root).is_err());
    // The 30s retry loop must not read state or start an incremental/retry
    // worker while the durable pause latch is set. L7 keeps the poll loop alive
    // for `update_enabled`, so the invariant is "nothing starts", not the bool.
    let starts = crate::backfill_util::test_watch_worker_starts(root);
    let pending_before = DAILY_UPDATE_PENDING.swap(false, Ordering::SeqCst);
    let parses = daily_tick_parse_count(root);
    let _keep = daily_retry_tick(state.clone(), 20, true, Utc::now());
    assert_eq!(daily_tick_parse_count(root), parses);
    assert!(starts.snapshot().is_empty());
    // With the schedule switch off the paused latch also stops the loop.
    assert!(!daily_retry_tick(state.clone(), 20, false, Utc::now()));
    assert!(starts.snapshot().is_empty());
    DAILY_UPDATE_PENDING.store(pending_before, Ordering::SeqCst);

    // Requery is read-only even while paused and must return the stored row.
    let rows = read_candles(root, "D", "FOO");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].close, 1.5);
    assert_eq!(std::fs::read(&foo_path).unwrap(), foo_bytes);
    assert_eq!(std::fs::read(&map_path).unwrap(), map_bytes);
    assert_eq!(std::fs::read(&ledger_path).ok(), ledger_bytes);
    // No legacy coordinate or updater state was created by the paused store.
    assert!(!temp.0.join("candle-store/us/D/FOO.csv").exists());
    assert!(!update_state.exists());
}

#[test]
fn b33b_s2c_delisted_prior_life_gap_write_is_refused() {
    use crate::us_ticker_identity::identity_map::{
        AttributionGrade, IdentityRecord, ValidityBasis,
    };

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    write_manifest(root, &[("DELST", "NAS")]);

    let mut old = IdentityRecord::new("DELST", "NAS", None, None, None, 1).unwrap();
    old.valid_from = Some(
        chrono::NaiveDate::parse_from_str("2010-01-01", "%Y-%m-%d").unwrap(),
    );
    old.valid_to = Some(
        chrono::NaiveDate::parse_from_str("2013-07-02", "%Y-%m-%d").unwrap(),
    );
    old.validity_basis = ValidityBasis::RegistryOverride;
    old.grade = AttributionGrade::FinalProven;
    old.evidence_urls = vec!["https://example.test/filing".into()];
    let old_key = old.security_key().clone();
    crate::us_ticker_identity::IdentityMapStore::new(&coords::identity_dir(root))
        .register(old)
        .unwrap();

    // A bar after the proven close must not mint a fresh provisional life.
    let error = runtime
        .block_on(write_with_proof(
            root,
            "D",
            "DELST",
            &[bar("2016-07-01", 7., 8., 6., 7.5, 10.)],
        ))
        .unwrap_err();
    assert!(
        error.to_string().contains("no_active_ticker_lifecycle"),
        "{error}"
    );
    assert!(!coords::by_id_csv_path(root, "D", &old_key).unwrap().exists());
    assert!(!temp.0.join("candle-store/us/D/DELST.csv").exists());
}
