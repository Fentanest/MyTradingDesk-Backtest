use super::*;
use crate::candle::Candle;

fn fixture(root: &Path, period: &str, symbol: &str, raw: &str) -> PathBuf {
    let path = root.join(format!("candle-store/us/{period}/{symbol}.csv"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, raw).unwrap();
    path
}
const OLD: &str = "1325462400,10.000,10.000,10.000,10.000,0\n"; // 2012-01-02 holiday
const NOW: &str = "1788220800,20,21,19,20,100\n"; // 2026-09-01

#[tokio::test]
async fn tr1_dry_run_apply_hashes_all_periods_and_calendar_recovery() {
    let (_temp, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let root_path = Path::new(&root);
    crate::series_ledger_store::test_add_calendar_dates(root_path, &["20260831"]);
    for symbol in ["GPRO", "INMD", "LOOP"] {
        for period in ["D", "W", "M", "Y", "1m"] {
            fixture(root_path, period, symbol, &format!("{OLD}{NOW}"));
        }
    }
    fixture(root_path, "D", "ACET", &format!("{OLD}{NOW}"));
    let same_company = fixture(root_path, "D", "ACV", OLD);
    let same_company_before = fs::read(&same_company).unwrap();
    let mut p = plan(root_path).unwrap();
    assert_eq!(p.files.len(), 16);
    assert!(p.excluded.is_empty());
    assert!(p
        .files
        .iter()
        .any(|f| f.coordinate == "candle-store/us/D/ACET.csv"));
    assert!(!root_path.join("candle-store/_quarantine").exists());
    for f in &p.files {
        assert_eq!(
            sha(&fs::read(root_path.join(&f.coordinate)).unwrap()),
            f.before_sha256
        );
    }
    let (out_of_scope, _, _) = describe(&root, "candle-store/us/D/ACV.csv", OLD).unwrap();
    p.files.push(out_of_scope);
    assert_eq!(
        apply(root_path, &p, |_| Ok(()))
            .await
            .unwrap_err()
            .to_string(),
        "coordinate outside cleanup scope"
    );
    p.files.pop();
    assert!(!root_path.join("candle-store/_quarantine").exists());
    apply(root_path, &p, |_| Ok(())).await.unwrap();
    for f in &p.files {
        assert_eq!(f.moved_rows, 1);
        assert_eq!(
            sha(&fs::read(root_path.join(&f.coordinate)).unwrap()),
            f.after_sha256
        );
        let dir = archive(&root, &f.coordinate, &format!("{OLD}{NOW}")).unwrap();
        assert_eq!(
            fs::read(dir.join("original.csv")).unwrap(),
            format!("{OLD}{NOW}").as_bytes()
        );
        assert_eq!(fs::read(dir.join("rejected.csv")).unwrap(), OLD.as_bytes());
        assert!(crate::candle_wal::is_committed(&root, &f.coordinate).unwrap());
    }
    assert_eq!(fs::read(same_company).unwrap(), same_company_before);
    // Existing updater/UC-3 merge entry now projects normally, even if the
    // response repeats the former security's holiday. No calendar weakening.
    for symbol in ["GPRO", "INMD", "LOOP", "ACET"] {
        crate::us_candle_store::merge_write(
            &root,
            "D",
            symbol,
            &[
                Row::parse(OLD.trim()).unwrap().candle,
                Row::parse(NOW.trim()).unwrap().candle,
            ],
        )
        .await
        .unwrap();
        assert_eq!(
            crate::us_candle_store::read_candles(&root, "D", symbol).len(),
            1
        );
    }
    drop(owner);
    let _restart = crate::series_ledger_store::test_recover_physical_store(&root);
    // Idempotence applies to the pinned plan before any subsequent writer.
    // Updates above produce byte-identical CSVs, so the same plan still works.
    apply(root_path, &p, |_| Ok(())).await.unwrap();
}

#[tokio::test]
async fn tr1_interrupt_before_and_after_wal_commit_resumes_archived_plan() {
    for physical in [false, true] {
        for phase in [1, 2, 3, 4, 5, 6] {
            let legacy_temp = super::super::tests::TempRoot::new();
            let (_temp, owner, root) = if physical {
                let (temp, owner, root) = crate::series_ledger_store::test_empty_physical_store();
                (Some(temp), owner, root)
            } else {
                let root = legacy_temp.0.path().to_path_buf();
                let owner = crate::series_ledger_store::test_owner(&root);
                (None, owner, root.to_str().unwrap().to_owned())
            };
            let path = fixture(Path::new(&root), "D", "GPRO", &format!("{OLD}{NOW}"));
            let p = plan(Path::new(&root)).unwrap();
            if phase == 3 {
                crate::candle_wal::COMMIT_FAULT.with(|s| {
                    *s.borrow_mut() = Some((
                        PathBuf::from(&root),
                        crate::series_ledger_store::StoreError::new(
                            crate::series_ledger_store::ErrorKind::StorageUnavailable,
                            "TR-1 injected COMMIT interruption",
                        ),
                    ))
                });
            }
            if phase >= 4 {
                crate::candle_wal::identity_cleanup::BEFORE_RENAME.with(|s| s.set(true));
            }
            let result = apply(Path::new(&root), &p, |step| {
                if step == phase {
                    anyhow::bail!("TR-1 injected interruption");
                }
                Ok(())
            })
            .await;
            assert!(result.is_err(), "phase {phase}");
            if phase >= 5 {
                crate::candle_wal::identity_cleanup::tear_first_prepare(
                    &root,
                    &p.files[0].coordinate,
                    phase == 6,
                );
            }
            drop(owner);
            // Offline tool reacquires existing owner BEFORE normal startup replay:
            // PREPARE-only v2 remains fail-closed for ordinary engine startup.
            let _restart = StoreHandle::open_existing_owner(
                Path::new(&root),
                &Caps::default(),
                Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
            )
            .unwrap();
            apply(Path::new(&root), &p, |_| Ok(())).await.unwrap();
            assert_eq!(sha(&fs::read(path).unwrap()), p.files[0].after_sha256);
            assert!(crate::candle_wal::is_committed(
                &root,
                &p.files[0].coordinate
            ).unwrap());
        }
    }
}

#[tokio::test]
async fn tr1_sckt_synthetic_only_and_changed_input_refused() {
    let temp = super::super::tests::TempRoot::new();
    let root = temp.0.path().to_path_buf();
    let _owner = crate::series_ledger_store::test_owner(&root);
    // Calendar dates come from the ledger fixture owner, not copied ledger paths.
    crate::series_ledger_store::test_add_calendar_dates(
        &root,
        &["20130311", "20130312", "20140626", "20160622"],
    );
    let raw="1362960000,10,10,10,10,0\n1363046400,10,10,10,10,0\n1403740800,10,11,9,10,50\n1466467200,10,10,10,10,0\n1466553600,10,10,10,10,0\n";
    let path = fixture(&root, "D", "SCKT", raw);
    let p = plan(&root).unwrap();
    assert_eq!(p.files[0].moved_rows, 3);
    apply(&root, &p, |_| Ok(())).await.unwrap();
    let rows = crate::candle_csv::read(&path).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.candle.volume == 50.));
    fs::write(&path, NOW).unwrap();
    assert!(apply(&root, &p, |_| Ok(())).await.is_err());
}

#[tokio::test]
async fn tr1_same_company_rows_unchanged_and_domestic_guard_excluded() {
    let temp = super::super::tests::TempRoot::new();
    let root = temp.0.path().to_path_buf();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let root = root.to_str().unwrap();
    let rows = [
        Candle::new(86400, 10., 11., 9., 10., 100.),
        Row::parse(NOW.trim()).unwrap().candle,
    ];
    crate::us_candle_store::merge_write(root, "D", "ACV", &rows)
        .await
        .unwrap();
    assert_eq!(crate::us_candle_store::read_candles(root, "D", "ACV"), rows);
    assert!(!coordinate_excluded(root, "candle-store/krx/D/GPRO.csv", &rows[0]).unwrap());
}

#[test]
fn tr1_cli_dry_run_requires_explicit_plan_and_refuses_tampered_plan() {
    let temp = super::super::tests::TempRoot::new();
    let root = temp.0.path().to_path_buf();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let path = fixture(&root, "D", "GPRO", &format!("{OLD}{NOW}"));
    let plan_path = root.join("tr1-plan.json");
    let args = vec![
        "dry-run".into(),
        root.to_str().unwrap().into(),
        plan_path.to_str().unwrap().into(),
    ];
    run(&args).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{OLD}{NOW}"));
    let mut args = args;
    args[0] = "apply".into();
    run(&args).unwrap();
    run(&args).unwrap();
    let mut p: Plan = serde_json::from_slice(&fs::read(&plan_path).unwrap()).unwrap();
    p.files[0].moved_rows += 1;
    fs::write(&plan_path, serde_json::to_vec(&p).unwrap()).unwrap();
    assert!(run(&args).is_err());
    assert!(run(&[]).is_err());
}

#[test]
fn tr1_projection_retires_old_dates_preserves_same_company_and_sckt_real_dates() {
    let temp = super::super::tests::TempRoot::new();
    let root = temp.0.path().to_path_buf();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let root = root.to_str().unwrap();
    let rows = [Row::parse(NOW.trim()).unwrap()];
    for symbol in ["GPRO", "ACET", "ACV", "SCKT"] {
        let c = format!("candle-store/us/D/{symbol}.csv");
        let mut existing =
            crate::data_integrity_ledger::project_wal_coordinate(root, &c, None, &rows, None)
                .unwrap();
        let mut old = existing.dates[0].clone();
        old.trading_date = "20140625".into();
        existing.dates.push(old);
        let projected = crate::data_integrity_ledger::project_wal_coordinate(
            root,
            &c,
            Some(existing),
            &rows,
            None,
        )
        .unwrap();
        assert_eq!(projected.dates.len(), if symbol == "ACV" { 2 } else { 1 });
    }
    assert!(
        retain_projected_date(
            "",
            "candle-store/us/D/SCKT.csv",
            "20140625",
            true,
            1
        )
        .unwrap()
    );
    assert!(
        retain_projected_date(
            "",
            "candle-store/us/D/SCKT.csv",
            "20140625",
            false,
            0
        )
        .unwrap()
    );
}

fn dated(day: &str, volume: u64) -> String {
    let ts = NaiveDate::parse_from_str(day, "%Y%m%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    format!("{ts},10,10,10,10,{volume}\n")
}

#[tokio::test]
async fn tr1_fix1_sckt_review_reproduction_and_real_rows_preserved() {
    let (_temp, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let root = Path::new(&root);
    crate::series_ledger_store::test_add_calendar_dates(
        root,
        &["20120103", "20120914", "20160622"],
    );
    let raw = [
        dated("20120103", 25),
        dated("20120220", 0),
        dated("20120914", 0),
        dated("20130312", 0),
        dated("20160622", 35),
    ]
    .concat();
    let path = fixture(root, "D", "SCKT", &raw);
    let p = plan(root).expect("SCKT synthetic holidays must not abort plan");
    assert_eq!(p.files.len(), 1);
    assert_eq!(p.files[0].moved_rows, 3);
    assert_eq!(p.files[0].retained_rows, 2);
    apply(root, &p, |_| Ok(())).await.unwrap();
    assert_eq!(
        crate::candle_csv::read(&path)
            .unwrap()
            .iter()
            .map(|r| r.candle.volume)
            .collect::<Vec<_>>(),
        vec![25., 35.]
    );
}

#[tokio::test]
async fn tr1_fix1_bad_coordinate_does_not_abort_or_enter_apply() {
    let (_temp, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let root = Path::new(&root);
    // No calendar ledger rows at all: a received row without calendar proof is
    // planned normally. Only the unparseable coordinate is excluded.
    let bad = fixture(root, "D", "INMD", "bad csv\n");
    let good = fixture(root, "D", "GPRO", &format!("{OLD}{NOW}"));
    let p = plan(root).expect("one unparseable coordinate must only exclude itself");
    assert_eq!(p.files.len(), 1);
    assert!(p.files[0].coordinate.ends_with("GPRO.csv"));
    assert_eq!((p.files[0].moved_rows, p.files[0].retained_rows), (1, 1));
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["excluded"].as_array().unwrap().len(), 1);
    assert_eq!(
        json["excluded"][0]["coordinate"],
        "candle-store/us/D/INMD.csv"
    );
    assert!(json["excluded"][0]["candidate"].is_null());
    assert!(!json["excluded"][0]["reason"].as_str().unwrap().is_empty());
    fs::write(&bad, "changed after plan\n").unwrap();
    apply(root, &p, |_| Ok(())).await.unwrap();
    assert_eq!(fs::read_to_string(bad).unwrap(), "changed after plan\n");
    assert_eq!(sha(&fs::read(good).unwrap()), p.files[0].after_sha256);
}

#[tokio::test]
async fn tr1_fix1_period_nontrading_labels_and_direct_commits() {
    for physical in [false, true] {
        let legacy_temp = super::super::tests::TempRoot::new();
        let (_temp, _owner, root) = if physical {
            let (temp, owner, root) = crate::series_ledger_store::test_empty_physical_store();
            (Some(temp), owner, root)
        } else {
            let owner = crate::series_ledger_store::test_owner(&legacy_temp.0);
            (None, owner, legacy_temp.0.to_str().unwrap().to_owned())
        };
        let root_path = Path::new(&root);
        crate::series_ledger_store::test_add_calendar_dates(root_path, &["20120103", "20120405"]);
        for period in ["W", "M", "Y"] {
            let raw = format!("{}{}{}", dated("20120405", 25), dated("20120406", 50), NOW);
            let path = fixture(root_path, period, "SCKT", &raw);
            let p = plan(root_path).unwrap();
            assert!(p.excluded.is_empty());
            let f = p
                .files
                .iter()
                .find(|f| f.coordinate == format!("candle-store/us/{period}/SCKT.csv"))
                .unwrap();
            assert_eq!((f.moved_rows, f.retained_rows), (1, 2));
            assert_eq!(f.policy["rules"][1]["kind"], "non_trading_period_label");
            apply(root_path, &p, |_| Ok(())).await.unwrap();
            let before = fs::read(&path).unwrap();
            let rows = [Row::parse(dated("20120406", 50).trim()).unwrap()];
            let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
            let result = match &permit {
                crate::series_ledger_store::RuntimeWritePermit::Legacy(p) => {
                    crate::candle_wal::commit(p, &root, &path, &rows[..])
                }
                crate::series_ledger_store::RuntimeWritePermit::New(p) => {
                    crate::candle_wal::commit_new(p, &root, &path, &rows[..])
                }
            };
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("ticker_identity_boundary"));
            assert_eq!(fs::read(&path).unwrap(), before);
            crate::candle_wal::merge_runtime(
                &permit,
                &root,
                &path,
                rows.to_vec(),
                period,
                crate::candle_wal::MergeMode::Upsert,
            )
            .unwrap();
            assert_eq!(fs::read(&path).unwrap(), before);
        }
    }
}

#[test]
fn tr1_fix1_all_excluded_and_parse_failure_are_reported() {
    let temp = super::super::tests::TempRoot::new();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    fixture(&temp.0, "D", "INMD", "bad csv\n");
    // Received row with no calendar entry: planned, not excluded.
    fixture(
        &temp.0,
        "D",
        "GPRO",
        &format!("{OLD}{}", dated("20250817", 100)),
    );
    let p = plan(&temp.0).unwrap();
    assert_eq!(p.files.len(), 1);
    assert!(p.files[0].coordinate.ends_with("GPRO.csv"));
    assert_eq!((p.files[0].moved_rows, p.files[0].retained_rows), (1, 1));
    assert_eq!(p.excluded.len(), 1);
    assert!(p.excluded[0].coordinate.ends_with("INMD.csv"));
    assert!(p.excluded[0].candidate.is_none());
}

// Explicit read-only evidence entrypoint. The ordinary test matrix never opens
// production inputs. Run only in a --network none, --read-only container with
// individually declared read-only candle/calendar/provenance mounts.
#[test]
#[ignore = "requires an explicitly mounted read-only operating snapshot"]
fn tr1_fix1_operating_readonly_plan() {
    let root = std::env::var("TR1_READONLY_ROOT").expect("explicit read-only root");
    let p = plan(Path::new(&root)).unwrap();
    println!("TR1_PLAN_JSON={}", serde_json::to_string(&p).unwrap());
    let mut expected = BTreeSet::new();
    for e in &registry().entries {
        if matches!(
            e.status,
            Status::IdentityUnverified | Status::SameCompanyVerified
        ) {
            continue;
        }
        for period in ["D", "W", "M", "Y", "1m"] {
            let coordinate = format!("candle-store/us/{period}/{}.csv", e.symbol);
            if Path::new(&root).join(&coordinate).is_file() {
                expected.insert(coordinate);
            }
        }
    }
    let observed: BTreeSet<_> = p
        .files
        .iter()
        .map(|f| f.coordinate.clone())
        .chain(p.excluded.iter().map(|f| f.coordinate.clone()))
        .collect();
    assert_eq!(
        observed, expected,
        "plan must cover every existing input coordinate"
    );
    assert_eq!(
        observed
            .iter()
            .map(|c| c.rsplit('/').next().unwrap())
            .filter(|file| entry(file.trim_end_matches(".csv")).unwrap().cik.is_none())
            .collect::<BTreeSet<_>>()
            .len(),
        18,
        "operating snapshot must cover all 18 original cleanup symbols"
    );
    assert_eq!(
        p.files
            .iter()
            .filter(|f| f.coordinate.ends_with("/SCKT.csv"))
            .count(),
        4
    );
    assert!(
        p.excluded.is_empty(),
        "operating coordinates excluded: {:?}",
        p.excluded
    );
}
