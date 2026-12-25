//! N15-R2 synthetic storage tests. F producer/cache policy itself belongs to R3.
use super::*;
use crate::{
    candle::Candle,
    candle_ingestion::{EndProof, IngestionKey, ProviderProof},
    session_display_candle::*,
    us_candle_store::{self},
};

const DAY: i64 = 1_788_220_800; // 2026-09-01 UTC midnight label

fn csv_path(root: &str, period: &str, symbol: &str) -> PathBuf {
    Path::new(root)
        .join("candle-store/us")
        .join(period)
        .join(format!("{symbol}.csv"))
}

fn root() -> crate::test_temp::TestTempDir {
    crate::test_temp::TestTempDir::new("n15-r2")
}

fn display(start: i64, kind: DisplayBarKind) -> SessionDisplayCandle {
    let session = crate::us_session::at(start);
    let date_label = chrono::NaiveDate::parse_from_str(&session.trading_date, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    SessionDisplayCandle {
        identity: DisplayIdentity {
            schema: 1,
            symbol: "AAPL".into(),
            period: DisplayPeriod::D,
            trading_date: session.trading_date,
            session_code: session.code.into(),
            session_start_ts: start,
            authority_generation: format!("fixture-{start}"),
        },
        forming_bar: Some(DisplayOhlcv {
            time: date_label,
            open: 100.0,
            high: 102.0,
            low: 99.0,
            close: 101.0,
            volume: 10.0,
        }),
        bar_kind: kind,
        state: "forming".into(),
        reason: None,
        price_basis: "official_regular".into(),
        window_start: start,
        window_end: start + 60,
        observed_one_minute_count: 1,
        verified_no_trade_count: 0,
        required_prefix_count: 1,
        evidence_generation: "synthetic".into(),
        data_as_of: Some(start + 60),
        observed_at: start + 60,
        valid_until: start + 120,
        retry_at: None,
    }
}

fn snapshot(root: &str) -> BTreeMap<String, String> {
    fn walk(base: &Path, path: &Path, out: &mut BTreeMap<String, String>) {
        if !path.exists() {
            return;
        }
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                out.insert(
                    path.strip_prefix(base).unwrap().to_str().unwrap().into(),
                    sha(&fs::read(path).unwrap()),
                );
            }
        }
    }
    let base = Path::new(root);
    let mut result = BTreeMap::new();
    // Includes temp files/descriptors/settlements, not only canonical *.csv.
    for dir in [
        "candle-store",
        "candle-ingestion/wal",
        "candle-ingestion/row-proofs",
        "candle-ingestion/staging",
    ] {
        walk(base, &base.join(dir), &mut result);
    }
    result
}

fn unchanged(root: &str, before: &BTreeMap<String, String>, stage: &str) {
    let after = snapshot(root);
    assert_eq!(before, &after, "{stage}");
    println!(
        "N15_HASH {}",
        serde_json::json!({"stage":stage,"before_sha256":sha(&serde_json::to_vec(before).unwrap()),"files":after.len(),"sha256":sha(&serde_json::to_vec(&after).unwrap()),"manifest":after})
    );
}

fn refused<T: std::fmt::Debug>(result: Result<T>) {
    let error = result.unwrap_err();
    assert!(error.to_string().starts_with("display_only:"), "{error:#}");
}

async fn force_all(root: &str, d: &SessionDisplayCandle) {
    refused(us_candle_store::merge_write(root, "D", "AAPL", d).await);
    let owner = crate::series_ledger_store::test_owner(root);
    let permit = owner.try_legacy_write().unwrap();
    let path = csv_path(root, "D", "AAPL");
    refused(commit_steps(&permit, root, &path, d, |_| {
        panic!("checkpoint before rejection")
    }));
    refused(commit(&permit, root, &path, d));
    for mode in [
        MergeMode::Upsert,
        MergeMode::MissingOnly,
        MergeMode::Replace,
    ] {
        refused(merge(&permit, root, &path, d, "D", mode));
    }
    drop(permit);
    refused(merge_runtime(
        &owner.try_runtime_write().unwrap(),
        root,
        &path,
        d,
        "D",
        MergeMode::Upsert,
    ));
}

#[tokio::test]
async fn n15_r2_us_admission_precedes_owner_and_proof_creation() {
    let root_dir = root();
    let root = root_dir.as_str().to_owned(); // deliberately no registered ledger owner
    let before = snapshot(&root);
    for kind in [
        DisplayBarKind::OwnFeedAggregate,
        DisplayBarKind::ProviderUnsettled,
        DisplayBarKind::QuoteSeed,
    ] {
        let d = display(DAY + 8 * 3600, kind);
        refused(us_candle_store::merge_write(&root, "D", "AAPL", &d).await);
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    unchanged(&root, &before, "us-admission-empty-root");
}

// Unit 2: merge_write classifies the captured raw response, which must carry the row block.
const SYNTHETIC_RAW: &str = "{\"rsp_cd\":\"00000\",\"g3203OutBlock1\":[],\"g3204OutBlock1\":[]}";

fn proof(period: &str, provider: &str) -> ProviderProof {
    ProviderProof {
        provider: provider.into(),
        endpoint_tr: if provider == "kis" {
            "HHDFS76240000"
        } else if period == "1m" {
            "g3203"
        } else {
            "g3204"
        }
        .into(),
        request_date_start: "20260901".into(),
        request_date_end: "20260902".into(),
        request_hash: sha(format!("synthetic {period} {provider}").as_bytes()),
        raw_response: SYNTHETIC_RAW.into(),
        response_hash: sha(SYNTHETIC_RAW.as_bytes()),
        end_proof: Some(EndProof::TrContN),
        ..Default::default()
    }
}

async fn seed_official(root: &str) {
    // Legacy-coordinate display fixture: keep `LegacyV0` explicit so D511's
    // empty-store auto-initialization does not move the asserted paths.
    if matches!(
        crate::us_ticker_identity::coords::detect_layout(root).unwrap(),
        crate::us_ticker_identity::coords::UsStoreLayout::Empty
    ) {
        let anchor = Path::new(root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    }
    if !crate::provider_bad_rows::path(root).exists() {
        crate::provider_bad_rows::tests::initialize(root);
    }
    for period in ["1m", "D", "W", "M", "Y"] {
        let ts = if period == "1m" { DAY + 14 * 3600 } else { DAY };
        let bars = [Candle::new(ts, 100.0, 102.0, 99.0, 101.0, 10.0)];
        crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(proof(period, "ls"));
            assert_eq!(
                us_candle_store::merge_write(root, period, "AAPL", &bars)
                    .await
                    .unwrap(),
                1
            );
        })
        .await;
        let rows = crate::candle_csv::read(&csv_path(root, period, "AAPL")).unwrap();
        assert_eq!(rows[0].source, "ls");
        assert!(!rows[0].proof_id.is_empty());
    }
}

#[tokio::test]
async fn n15_r2_four_boundaries_restart_cache_restore_leave_storage_unchanged() {
    let root_dir = root();
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    seed_official(&root).await;
    let before = snapshot(&root);
    assert!(before.keys().any(|p| p.contains("row-proofs/")));
    assert!(before.keys().any(|p| p.ends_with(".wal")));
    // EDT: 04:00 / 09:30 / 16:00 / 20:00. Check both sides of each boundary.
    for offset in [8 * 3600, 13 * 3600 + 30 * 60, 20 * 3600, 24 * 3600] {
        for delta in [-1, 0] {
            for kind in [
                DisplayBarKind::OwnFeedAggregate,
                DisplayBarKind::ProviderUnsettled,
                DisplayBarKind::QuoteSeed,
            ] {
                let d = display(DAY + offset + delta, kind);
                for _ in 0..2 {
                    force_all(&root, &d).await;
                }
                let bytes = serde_json::to_vec(&d).unwrap();
                let restored: SessionDisplayCandle = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(d, restored); // cache round trip must retain identity/type
                force_all(&root, &restored).await;
            }
            unchanged(
                &root,
                &before,
                &format!("boundary-{offset}-{delta}-cache-restored"),
            );
        }
    }
    let d = display(DAY + 24 * 3600, DisplayBarKind::OwnFeedAggregate);
    // Restore a serialized display in an actual new process, with fresh caches.
    fs::write(
        Path::new(&root).join("display-fixture.json"),
        serde_json::to_vec(&d).unwrap(),
    )
    .unwrap();
    drop(owner);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "candle_wal::n15_display_storage_tests::n15_r2_restart_child",
            "--nocapture",
        ])
        .env("N15_R2_RESTART_ROOT", &root)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    unchanged(&root, &before, "after-process-restart");
}

#[tokio::test]
async fn n15_r2_restart_child() {
    let Ok(root) = std::env::var("N15_R2_RESTART_ROOT") else {
        return;
    };
    let _owner = crate::series_ledger_store::test_owner(&root);
    let before = snapshot(&root);
    recover_all(&root).unwrap();
    let d: SessionDisplayCandle =
        serde_json::from_slice(&fs::read(Path::new(&root).join("display-fixture.json")).unwrap())
            .unwrap();
    force_all(&root, &d).await;
    assert_eq!(
        us_candle_store::read_range(&root, "D", "AAPL", None, None).len(),
        1
    );
    unchanged(&root, &before, "fresh-process-recovery-and-cache");
}

#[tokio::test]
async fn n15_r2_official_same_date_staging_legacy_and_kis_remain_writable() {
    let root_dir = root();
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let d = display(DAY + 20 * 3600, DisplayBarKind::ProviderUnsettled);
    force_all(&root, &d).await;
    seed_official(&root).await; // independently collected same-date official D succeeds
    let key = IngestionKey {
        asset: "index_kr".into(),
        market: "krx".into(),
        symbol: "001".into(),
        timeframe: "D".into(),

        physical_id: None,
        identity_map_revision: None,};
    let bars = [Candle::new(DAY, 100.0, 102.0, 99.0, 101.0, 10.0)];
    crate::candle_provenance::scope(async {
        let mut page = proof("D", "ls");
        page.endpoint_tr = "t8429".into();
        crate::candle_provenance::capture(page);
        assert_eq!(
            crate::candle_ingestion::stage_page_and_commit(
                &root,
                "n15-official",
                &key,
                "001",
                "ls",
                &bars,
                false
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(
            crate::candle_ingestion::stage_page_and_commit(
                &root,
                "n15-official",
                &key,
                "001",
                "ls",
                &[],
                true
            )
            .await
            .unwrap(),
            1
        );
    })
    .await;
    let legacy_path = csv_path(&root, "D", "LEGACY");
    create_parent(&legacy_path).unwrap();
    fs::write(&legacy_path, format!("{DAY},100,102,99,101,10\n")).unwrap();
    let legacy = crate::candle_csv::read(&legacy_path).unwrap();
    assert_eq!(legacy[0].source, "legacy_unattributed");
    let permit = owner.try_legacy_write().unwrap();
    merge(&permit, &root, &legacy_path, legacy, "D", MergeMode::Upsert).unwrap();
    let kis_path = csv_path(&root, "D", "KIS");
    let rows = crate::candle_provenance::attribute_with(
        &root,
        &coordinate(&root, &kis_path).unwrap(),
        &bars,
        "D",
        vec![proof("D", "kis")],
    )
    .unwrap();
    merge(&permit, &root, &kis_path, rows, "D", MergeMode::Upsert).unwrap();
    assert_eq!(crate::candle_csv::read(&kis_path).unwrap()[0].source, "kis");
    drop(permit);
    let before = snapshot(&root);
    recover_all(&root).unwrap();
    force_all(&root, &d).await;
    unchanged(&root, &before, "official-staging-legacy-kis-recovery");
}

#[test]
fn n15_r2_display_has_no_storage_conversions() {
    // Ambiguity becomes a compile error if a forbidden conversion is introduced.
    macro_rules! assert_not_impl {
        ($ty:ty, $bound:path) => {{
            trait AmbiguousIfImpl<A> {
                fn check() {}
            }
            impl<T: ?Sized> AmbiguousIfImpl<()> for T {}
            struct Marker;
            impl<T: ?Sized + $bound> AmbiguousIfImpl<Marker> for T {}
            let _ = <$ty as AmbiguousIfImpl<_>>::check;
        }};
    }
    assert_not_impl!(SessionDisplayCandle, Into<Candle>);
    assert_not_impl!(SessionDisplayCandle, Into<Row>);
    assert_not_impl!(SessionDisplayCandle, AsRef<[Candle]>);
    assert_not_impl!(SessionDisplayCandle, std::ops::Deref);
    assert_not_impl!(&SessionDisplayCandle, Into<Candle>);
    assert_not_impl!(&'static SessionDisplayCandle, Into<&'static [Candle]>);
    assert_not_impl!(DisplayOhlcv, Into<Candle>);
    println!("N15 compile-time negative conversion assertions: 7");
}

#[tokio::test]
async fn n15_r2_physical_v2_final_guard_precedes_descriptor_and_temp() {
    use crate::series_ledger_store::{migration, Caps};
    let root_dir = root();
    let root = root_dir.as_str().to_owned();
    drop(crate::series_ledger_store::test_owner(&root));
    let base = Path::new(&root);
    let work = crate::test_temp::TestTempDir::new("n15-r2-migration");
    fs::create_dir_all(&work).unwrap();
    let source = base.join("candle-ingestion/series-date-ledger.json");
    create_parent(&source).unwrap();
    fs::write(
        &source,
        include_bytes!("../../contracts/fixtures/series-ledger-v2/logical-full-canonical.json"),
    )
    .unwrap();
    let hash = sha(&fs::read(&source).unwrap());
    let head = "d".repeat(40);
    let caps = Caps::default();
    migration::import_or_resume(&migration::ImportRequest {
        data_root: base,
        work_dir: &work,
        source: &source,
        source_sha256: &hash,
        migration_id: "n15-r2",
        expected_head: &head,
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
        resume: false,
    })
    .unwrap();
    migration::verify(migration::VerifyRequest {
        data_root: base,
        work_dir: &work,
        source: &source,
        source_sha256: &hash,
        migration_id: "n15-r2",
        expected_head: &head,
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
    })
    .unwrap();
    migration::activate(
        base,
        &work,
        &source,
        &hash,
        "n15-r2",
        &head,
        None,
        &caps,
        std::sync::Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )
    .unwrap();
    let owner = crate::series_ledger_store::test_owner(&root);
    let permit = owner.try_new_write().unwrap();
    let path = csv_path(&root, "D", "AAPL");
    let before = snapshot(&root);
    for kind in [
        DisplayBarKind::ProviderUnsettled,
        DisplayBarKind::OwnFeedAggregate,
        DisplayBarKind::QuoteSeed,
    ] {
        let d = display(DAY + 20 * 3600, kind);
        refused(commit_new(&permit, &root, &path, &d));
        refused(merge_runtime(
            &owner.try_runtime_write().unwrap(),
            &root,
            &path,
            &d,
            "D",
            MergeMode::Upsert,
        ));
    }
    unchanged(&root, &before, "physical-v2-empty-root-final-guard");
    drop(permit);
    seed_official(&root).await;
    let before = snapshot(&root);
    recover_all(&root).unwrap();
    unchanged(&root, &before, "physical-v2-official-recovery");
}

#[tokio::test]
async fn ax_producer_replay_boundaries_restart_and_display_writer_hash_invariance() {
    let root_dir = root();
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    seed_official(&root).await;
    let before = snapshot(&root);
    for p in ["D", "W", "M", "Y"] {
        let mut display = display(DAY + 20 * 3600, DisplayBarKind::AfterExtendedRegular);
        display.identity.period = serde_json::from_value(serde_json::json!(p)).unwrap();
        assert_eq!(display.bar_kind, DisplayBarKind::AfterExtendedRegular);
        force_all(&root, &display).await;
        let bytes = serde_json::to_vec(&display).unwrap();
        let restored: SessionDisplayCandle = serde_json::from_slice(&bytes).unwrap();
        refused(us_candle_store::merge_write(&root, p, "AAPL", &restored).await);
        unchanged(&root, &before, &format!("ax-{p}-display-roundtrip"));
    }
    drop(owner);
    let owner = crate::series_ledger_store::test_owner(&root);
    recover_all(&root).unwrap();
    unchanged(&root, &before, "ax-owner-restart");
    drop(owner);
    fs::remove_dir_all(root).unwrap();
}
