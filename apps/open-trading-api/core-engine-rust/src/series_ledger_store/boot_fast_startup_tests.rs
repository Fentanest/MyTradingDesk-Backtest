//! Startup classification must never become content/coverage authority.
use super::*;
use crate::boot_recovery_metrics::{Capture, Source};

fn settled_path(data: &Temp, c: &str) -> PathBuf {
    let records = records(&wal(data, c));
    let tx = records
        .iter()
        .rev()
        .find(|r| r["kind"] == "PREPARE")
        .unwrap()["tx_id"]
        .as_str()
        .unwrap();
    data.path()
        .join(format!("candle-ingestion/wal/{tx}.settled.json"))
}
fn startup_counts(data: &Temp) -> crate::boot_recovery_metrics::Counts {
    let capture = Capture::start(false);
    candle_wal::recover_startup(data.path().to_str().unwrap()).unwrap();
    capture.counts()
}
#[test]
fn boot_fast_startup_skips_settled_but_runtime_keeps_content_authority() {
    let (data, handle) = empty_store();
    let root = data.path().to_str().unwrap();
    let input = rows(&data, COORDINATE, DAY);
    commit(&data, &handle, COORDINATE, &input).unwrap();
    let before = tree_bytes(data.path());
    for _ in 0..2 {
        let count = startup_counts(&data);
        assert_eq!(
            (
                count.skipped_settled,
                count.verified,
                count.pending,
                count.full_attempted
            ),
            (1, 0, 0, 0)
        );
        for source in [Source::Csv, Source::Proof, Source::Raw] {
            assert_eq!(count.bytes[source as usize], 0);
        }
        for source in [
            Source::Wal,
            Source::Descriptor,
            Source::Settled,
            Source::Metadata,
        ] {
            assert!(count.bytes[source as usize] > 0);
        }
        assert_eq!(tree_bytes(data.path()), before);
    }
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(
        &fs::read(crate::candle_provenance::path(root, &input[0].proof_id)).unwrap(),
    )
    .unwrap();
    fs::write(
        data.path().join(&proof.provider_proofs[0].raw_response_ref),
        b"changed",
    )
    .unwrap();
    let count = startup_counts(&data);
    assert_eq!((count.skipped_settled, count.full_attempted), (1, 0));
    assert_eq!(handle.recovery_status()["pending_count"], 0);
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    // An observer detects the failure without mutating the pending display.
    assert_eq!(handle.recovery_status()["pending_count"], 0);
    let capture = Capture::start(false);
    candle_wal::recover_all(root).unwrap();
    assert_eq!(
        (
            capture.counts().skipped_settled,
            capture.counts().full_attempted
        ),
        (0, 1)
    );
    drop(capture);
    let capture = Capture::start(false);
    candle_wal::recover_coordinates(root, &[COORDINATE.into()]).unwrap();
    assert_eq!(
        (
            capture.counts().skipped_settled,
            capture.counts().full_attempted
        ),
        (0, 1)
    );
    drop(capture);
    let before_wal = fs::read(wal(&data, COORDINATE)).unwrap();
    let capture = Capture::start(false);
    assert!(commit(&data, &handle, COORDINATE, &input)
        .unwrap_err()
        .to_string()
        .contains("new PREPARE refused"));
    assert_eq!(capture.counts().skipped_settled, 0);
    assert!(capture.counts().full_attempted > 0);
    assert_eq!(fs::read(wal(&data, COORDINATE)).unwrap(), before_wal);
}

#[test]
fn boot_fast_startup_incomplete_conditions_fall_back_without_marker_repair() {
    for damage in [
        "prepare-only",
        "before-settled",
        "before-applied",
        "torn-tail",
        "middle-state",
        "later-commit",
        "missing-settled",
        "wrong-settled-tx",
        "negative-rows",
        "receipt-sha",
        "receipt-epoch",
        "receipt-digest",
        "pending",
        "marker",
    ] {
        let (data, handle) = empty_store();
        let c = COORDINATE;
        commit(&data, &handle, c, &rows(&data, c, DAY)).unwrap();
        let journal = wal(&data, c);
        let mut history = records(&journal);
        let settled = settled_path(&data, c);
        match damage {
            "prepare-only" => {
                history.truncate(1);
                write_records(&journal, &history);
            }
            "before-settled" | "before-applied" => {
                history.pop();
                write_records(&journal, &history);
                if damage == "before-settled" {
                    fs::remove_file(&settled).unwrap();
                }
            }
            "torn-tail" => {
                let mut bytes = fs::read(&journal).unwrap();
                bytes.extend_from_slice(b"NCW2\0\0");
                write(&journal, &bytes);
            }
            "middle-state" => {
                history.insert(0, serde_json::json!({"kind":"COMMIT","tx_id":"foreign"}));
                write_records(&journal, &history);
            }
            "later-commit" => {
                history.push(history[1].clone());
                write_records(&journal, &history);
            }
            "missing-settled" => fs::remove_file(&settled).unwrap(),
            "wrong-settled-tx" | "negative-rows" => {
                let mut value: Value =
                    serde_json::from_slice(&fs::read(&settled).unwrap()).unwrap();
                if damage == "wrong-settled-tx" {
                    value["tx_id"] = "other".into();
                } else {
                    value["rows_written"] = (-1).into();
                }
                write(&settled, &serde_json::to_vec(&value).unwrap());
            }
            "receipt-sha" | "receipt-epoch" | "receipt-digest" => {
                let file = payload(&data, c);
                let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
                let field = match damage {
                    "receipt-sha" => "new_sha",
                    "receipt-epoch" => "ledger_epoch",
                    _ => "projection_digest",
                };
                value["projection_receipt"][field] = "f".repeat(64).into();
                write(&file, &serde_json::to_vec(&value).unwrap());
            }
            "pending" => handle.set_projection_pending(c, Some("writer_busy")),
            "marker" => write(
                data.path().join(c).with_extension("csv.recovery-conflict"),
                b"critical",
            ),
            _ => unreachable!(),
        }
        let counts = startup_counts(&data);
        // A marker triggers actual revalidation, never a refusal by presence.
        assert_eq!(counts.skipped_settled, 0, "{damage}");
        assert_eq!(counts.full_attempted, 1, "{damage}");
        if damage == "marker" {
            assert_eq!(crate::candle_csv::read(&data.path().join(c)).unwrap(), rows(&data, c, DAY));
        }
        if damage == "missing-settled" {
            assert!(!settled.exists());
        }
        if matches!(damage, "before-settled" | "before-applied") {
            assert_applied(&data, &handle, c);
            assert_eq!(counts.redo_applied, 1);
        }
    }
    // Actual COMMIT with the previous receipt, not merely a removed APPLIED.
    let (data, handle) = pending();
    let count = startup_counts(&data);
    assert_eq!(
        (
            count.skipped_settled,
            count.full_attempted,
            count.redo_applied
        ),
        (0, 1, 1)
    );
    assert_applied(&data, &handle, COORDINATE);
}

#[test]
fn boot_fast_startup_scope_and_lock_guards_remain_fail_closed() {
    let (data, handle) = empty_store();
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    let path = data.path().join(COORDINATE);
    let lock = crate::backfill_util::file_lock(&path);
    {
        let _guard = lock.try_lock().unwrap();
        let count = startup_counts(&data);
        assert_eq!(
            (count.skipped_settled, count.pending, count.full_attempted),
            (0, 1, 0)
        );
    }
    let count = startup_counts(&data); // prior pending must be fully verified
    assert_eq!((count.skipped_settled, count.full_attempted), (0, 1));
    write(
        wal(&data, COORDINATE).with_extension("coordinate"),
        b"candle-store/us/D/ALIAS.csv",
    );
    let capture = Capture::start(false);
    assert!(candle_wal::recover_startup(data.path().to_str().unwrap()).is_err());
    assert_eq!(capture.counts().skipped_settled, 0);
    assert_eq!(capture.counts().scope_failed, 1);
    assert!(handle.try_new_write().is_err());
}

#[test]
fn boot_fast_startup_settles_explicit_retirement_while_collectors_paused() {
    let (data, handle) = empty_store();
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    // Automatic pause does not prevent an explicit durable retirement from settling.
    write(
        data.path().join("candle-ingestion/collectors-paused.json"),
        b"{}",
    );
    let receipt = data
        .path()
        .join("candle-ingestion/period-reset/coordinates")
        .join(format!("{}.json", sha(COORDINATE.as_bytes())));
    write(
        &receipt,
        &serde_json::to_vec(&serde_json::json!({
            "execution_id":"boot-fast-reset","coordinate":COORDINATE,"old_sha":sha(&fs::read(data.path().join(COORDINATE)).unwrap()),"wal_sha":sha(&fs::read(wal(&data,COORDINATE)).unwrap()),
            "stage":"Intent","receiving":false,"retirement":true
        }))
        .unwrap(),
    );
    let before_csv = fs::read(data.path().join(COORDINATE)).unwrap();
    let before_wal = fs::read(wal(&data, COORDINATE)).unwrap();
    let count = startup_counts(&data);
    assert_eq!(
        (count.skipped_settled, count.full_attempted, count.pending),
        (0, 0, 0)
    );
    assert_eq!(handle.recovery_status()["pending_count"], 0);
    let reset: Value = serde_json::from_slice(&fs::read(receipt).unwrap()).unwrap();
    assert_eq!(reset["stage"], "Settled");
    assert!(!data.path().join(COORDINATE).exists());
    assert!(!wal(&data, COORDINATE).exists());
    assert!(data.path().join("candle-ingestion/collectors-paused.json").exists());
    let bundle = data.path().with_file_name(format!("{}-kis-reimport", data.path().file_name().unwrap().to_str().unwrap()));
    let images = bundle.join("period-reset/boot-fast-reset").join(sha(COORDINATE.as_bytes()));
    assert_eq!(fs::read(images.join("canonical.csv")).unwrap(), before_csv);
    assert_eq!(fs::read(images.join("retired.wal")).unwrap(), before_wal);
    fs::remove_dir_all(bundle).unwrap();
}

#[test]
fn boot_fast_startup_transient_classifier_errors_fall_back_without_hiding_trust_errors() {
    let (data, handle) = empty_store();
    let root = data.path().to_str().unwrap();
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    let permit = handle.try_new_write().unwrap();
    let other = "candle-store/us/D/NEXT.csv";
    commit(&data, &handle, other, &rows(&data, other, DAY)).unwrap();
    assert_ne!(
        permit.view().active(),
        handle.try_read_view().unwrap().active()
    );
    let csv_lock = crate::backfill_util::file_lock(&data.path().join(COORDINATE));
    {
        let _csv = csv_lock.try_lock().unwrap();
        let _parse = handle.parse.try_lock().unwrap();
        // A changed ACTIVE needs a fresh view, whose parser is genuinely busy.
        assert!(!candle_wal::test_startup_settled(root, COORDINATE, &permit).unwrap());
    }
    for (errno, falls_back) in [(libc::EAGAIN, true), (libc::EACCES, false)] {
        paths::READ_FAULT.with(|fault| *fault.borrow_mut() = Some(("ACTIVE.json".into(), errno)));
        let result = candle_wal::test_startup_settled(root, COORDINATE, &permit);
        paths::READ_FAULT.with(|fault| *fault.borrow_mut() = None);
        if falls_back {
            assert!(!result.unwrap());
        } else {
            assert!(result.is_err());
        }
    }
    handle.check_startup_write().unwrap();
    drop(permit);
    let capture = Capture::start(false);
    candle_wal::recover_coordinates(root, &[COORDINATE.into()]).unwrap();
    assert_eq!(
        (
            capture.counts().skipped_settled,
            capture.counts().full_attempted
        ),
        (0, 1)
    );
    assert_applied(&data, &handle, COORDINATE);
}
