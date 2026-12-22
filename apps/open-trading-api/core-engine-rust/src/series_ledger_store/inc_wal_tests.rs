//! INC-WAL-1: synthetic COMMIT with the preceding tx's intact receipt.
use super::*;
use crate::{candle_csv::Row, candle_wal};

const COORDINATE: &str = "candle-store/us/D/FEP.csv";
const DAY: i64 = 1_788_307_200;

fn wal(data: &Temp, c: &str) -> PathBuf {
    data.path()
        .join("candle-ingestion/wal")
        .join(format!("{}.wal", sha(c.as_bytes())))
}
fn payload(data: &Temp, c: &str) -> PathBuf {
    data.path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), c))
}
fn records(path: &Path) -> Vec<Value> {
    let bytes = fs::read(path).unwrap();
    let mut offset = 0;
    let mut records = Vec::new();
    while offset < bytes.len() {
        assert_eq!(&bytes[offset..offset + 4], b"NCW2");
        let len = u32::from_be_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        records.push(serde_json::from_slice(&bytes[offset + 40..offset + 40 + len]).unwrap());
        offset += 40 + len;
    }
    records
}
fn write_records(path: &Path, records: &[Value]) {
    let mut bytes = Vec::new();
    for record in records {
        let body = serde_json::to_vec(record).unwrap();
        let len = (body.len() as u32).to_be_bytes();
        let mut hashed = len.to_vec();
        hashed.extend_from_slice(&body);
        bytes.extend_from_slice(b"NCW2");
        bytes.extend_from_slice(&len);
        bytes.extend_from_slice(&hex::decode(sha(&hashed)).unwrap());
        bytes.extend_from_slice(&body);
    }
    write(path, &bytes);
}
fn empty_store() -> (Temp, Arc<StoreHandle>) {
    let data = Temp::new();
    let handle = owner(&data);
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 1, &ledger);
    (data, handle)
}
fn rows(data: &Temp, c: &str, day: i64) -> Vec<Row> {
    attributed_gate_rows(
        data.path().to_str().unwrap(),
        c,
        day,
        &format!("inc-wal:{c}:{day}"),
    )
}
fn commit(data: &Temp, handle: &Arc<StoreHandle>, c: &str, rows: &[Row]) -> anyhow::Result<usize> {
    let permit = handle.try_new_write()?;
    let path = data.path().join(c);
    let lock = crate::backfill_util::file_lock(&path);
    let _csv = lock.try_lock().unwrap();
    candle_wal::commit_new(&permit, data.path().to_str().unwrap(), &path, rows)
}
// Model an already committed historical transaction directly. Runtime pressure
// is now rejected before PREPARE, but these on-disk pending images still exist.
fn stage_pending(data: &Temp, c: &str, rows: &[Row]) {
    let path = data.path().join(c);
    let body = rows.iter().map(Row::encode).collect::<String>();
    let new_sha = sha(body.as_bytes());
    let tx = format!("inc-pending-{new_sha}");
    let mut records = records(&wal(data, c));
    records.push(serde_json::json!({"kind":"PREPARE", "tx_id":tx,
        "coordinate":c, "old_sha":sha(&fs::read(&path).unwrap()),
        "new_sha":new_sha, "proof_ids":rows.iter().filter(|r| !r.proof_id.is_empty()).map(|r| r.proof_id.clone()).collect::<std::collections::BTreeSet<_>>(),
        "temp_name":"synthetic-pending.tmp"}));
    records.push(serde_json::json!({"kind":"COMMIT", "tx_id":tx}));
    write(&path, body.as_bytes());
    write_records(&wal(data, c), &records);
}
fn pending() -> (Temp, Arc<StoreHandle>) {
    let (data, handle) = empty_store();
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    stage_pending(&data, COORDINATE, &rows(&data, COORDINATE, DAY + 86_400));
    (data, handle)
}

fn assert_applied(data: &Temp, handle: &Arc<StoreHandle>, c: &str) {
    let root = data.path().to_str().unwrap();
    let (tx, new_sha) = candle_wal::test_committed_receipt(root, c);
    let records = records(&wal(data, c));
    assert_eq!(records.last().unwrap()["kind"], "APPLIED");
    assert_eq!(
        records
            .iter()
            .filter(|r| r["kind"] == "APPLIED" && r["tx_id"] == tx)
            .count(),
        1
    );
    assert!(data
        .path()
        .join(format!("candle-ingestion/wal/{tx}.settled.json"))
        .exists());
    let view = handle.try_read_view().unwrap();
    assert_eq!(
        candle_wal::new_projection(root, c, &view).unwrap(),
        ProjectionCheck::Satisfied
    );
    let coordinate = view.coordinate(c).unwrap();
    let receipt = coordinate.envelope.projection_receipt.as_ref().unwrap();
    assert_eq!(receipt.tx_id, tx);
    assert_eq!(receipt.new_sha, new_sha);
    assert_eq!(receipt.ledger_epoch, epoch());
    assert_eq!(
        receipt.projection_digest,
        projection_digest(&coordinate.envelope.logical).unwrap()
    );
}

#[test]
fn inc_wal_r1_hot_pressure_refused_before_prepare_and_historical_pending_recovers() {
    let (data, handle) = empty_store();
    let coordinates: Vec<_> = (0..14)
        .map(|n| format!("candle-store/us/D/F{n:03}.csv"))
        .collect();
    for c in &coordinates {
        commit(&data, &handle, c, &rows(&data, c, DAY)).unwrap();
    }
    let permit = handle.try_new_write().unwrap();
    let slots: Vec<_> = (0..handle.caps.hot_projection_concurrency)
        .map(|_| permit.begin_hot_projection().unwrap())
        .collect();
    for c in &coordinates {
        let next = rows(&data, c, DAY + 86_400);
        let before = tree_bytes(data.path());
        let error = commit(&data, &handle, c, &next).unwrap_err();
        let cause = error.downcast_ref::<StoreError>().unwrap();
        assert_eq!(cause.kind, ErrorKind::GenerationBusy);
        assert!(cause.detail.contains("hot projection concurrency cap"));
        assert_eq!(before, tree_bytes(data.path()));
        stage_pending(&data, c, &next);
    }
    drop((slots, permit, handle));
    let mut startup = Startup::acquire(data.path().to_str().unwrap());
    startup.error = candle_wal::recover_all(data.path().to_str().unwrap())
        .err()
        .map(|e| e.to_string());
    assert_eq!(startup.readiness()["ready"], true, "{:?}", startup.error);
    for c in &coordinates {
        assert_applied(&data, startup.owner.as_ref().unwrap(), c);
    }
    let before = tree_bytes(data.path());
    drop(startup);
    let restarted = owner(&data);
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(before, tree_bytes(data.path()));
    assert_eq!(restarted.memory_usage().1, 0);
}

#[test]
fn inc_wal_access_redoes_before_next_prepare_without_scanning_other_shards() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let before = tree_bytes(data.path());
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    assert_eq!(
        before,
        tree_bytes(data.path()),
        "observer remains read-only"
    );
    // An unrelated shard cannot be consulted by access redo.
    let unrelated = "candle-store/us/D/UNRELATED.csv";
    commit(&data, &handle, unrelated, &rows(&data, unrelated, DAY)).unwrap();
    write(payload(&data, unrelated), b"invalid");
    let old_tx = candle_wal::test_committed_receipt(root, COORDINATE).0;
    commit(
        &data,
        &handle,
        COORDINATE,
        &rows(&data, COORDINATE, DAY + 2 * 86_400),
    )
    .unwrap();
    let records = records(&wal(&data, COORDINATE));
    let applied = records
        .iter()
        .position(|r| r["kind"] == "APPLIED" && r["tx_id"] == old_tx)
        .unwrap();
    assert_eq!(records[applied + 1]["kind"], "PREPARE");
    assert_applied(&data, &handle, COORDINATE);
}

#[test]
fn inc_wal_redo_refuses_conflicts_without_mutation() {
    for mode in [
        "sha",
        "proof",
        "tx_path",
        "provenance",
        "epoch",
        "receipt_epoch",
        "digest",
        "tail",
        "prepare_only",
        "abort",
        "commit_abort",
        "applied_stale",
        "active_missing",
        "active_corrupt",
    ] {
        let (data, handle) = pending();
        let wal = wal(&data, COORDINATE);
        let payload = payload(&data, COORDINATE);
        let mut records = records(&wal);
        let prepare = records.len() - 2;
        match mode {
            "sha" => write(data.path().join(COORDINATE), b"wrong canonical"),
            "proof" => {
                records[prepare]["proof_ids"] = serde_json::json!(["foreign"]);
                write_records(&wal, &records);
            }
            "tx_path" => {
                records[prepare]["tx_id"] = "../outside-wal".into();
                records.last_mut().unwrap()["tx_id"] = "../outside-wal".into();
                write_records(&wal, &records);
            }
            "provenance" => {
                let path = data.path().join(COORDINATE);
                // Fixture construction deliberately inspects an unapplied
                // transaction; public readers must reject that state.
                let mut rows = fs::read_to_string(&path).unwrap().lines()
                    .map(Row::parse).collect::<anyhow::Result<Vec<_>>>().unwrap();
                rows[0].candle.close = 100.6;
                rows[0].seal(); // CSV/hash valid; original provider evidence is not.
                let bytes = rows.iter().map(Row::encode).collect::<String>();
                write(&path, bytes.as_bytes());
                records[prepare]["new_sha"] = sha(bytes.as_bytes()).into();
                write_records(&wal, &records);
            }
            "epoch" | "receipt_epoch" | "digest" => {
                let mut env = decode_coordinate(&fs::read(&payload).unwrap(), &Caps::default())
                    .unwrap()
                    .0;
                match mode {
                    "epoch" => env.ledger_epoch = "c".repeat(64),
                    "receipt_epoch" => {
                        env.projection_receipt.as_mut().unwrap().ledger_epoch = "c".repeat(64)
                    }
                    _ => {
                        env.projection_receipt.as_mut().unwrap().projection_digest = "c".repeat(64)
                    }
                }
                write(&payload, &encode(&env).unwrap());
            }
            "tail" => {
                let mut bytes = fs::read(&wal).unwrap();
                bytes.extend_from_slice(b"NCW");
                write(&wal, &bytes);
            }
            "prepare_only" => {
                records.pop();
                write_records(&wal, &records);
            }
            "abort" => {
                records.last_mut().unwrap()["kind"] = "ABORT".into();
                write_records(&wal, &records);
            }
            "commit_abort" | "applied_stale" => {
                records.push(serde_json::json!({"kind":if mode == "commit_abort" { "ABORT" } else { "APPLIED" },"tx_id":records[prepare]["tx_id"]}));
                write_records(&wal, &records);
            }
            "active_missing" => {
                fs::remove_file(data.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap()
            }
            "active_corrupt" => write(
                data.path().join(paths::NAMESPACE).join("ACTIVE.json"),
                b"{}",
            ),
            _ => unreachable!(),
        }
        let new_rows = rows(&data, COORDINATE, DAY + 2 * 86_400);
        let before = tree_bytes(data.path());
        let recovery = candle_wal::recover_all(data.path().to_str().unwrap());
        if mode.starts_with("active_") {
            assert!(recovery.is_err(), "{mode}");
        } else {
            recovery.unwrap();
            assert_eq!(handle.recovery_status()["pending_count"], 1, "{mode}");
        }
        assert!(
            commit(&data, &handle, COORDINATE, &new_rows).is_err(),
            "{mode}"
        );
        assert_eq!(before, tree_bytes(data.path()), "{mode}");
    }
}

#[test]
fn inc_wal_redo_retry_after_receipt_rename_fsync_failure_is_idempotent() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let csv = fs::read(data.path().join(COORDINATE)).unwrap();
    paths::WRITE_FAULT.with(|f| {
        *f.borrow_mut() = Some((
            "parent_fsync".into(),
            paths::payload_ref(&epoch(), COORDINATE),
        ))
    });
    candle_wal::recover_all(root).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 1);
    paths::WRITE_FAULT.with(|f| *f.borrow_mut() = None);
    assert_eq!(
        records(&wal(&data, COORDINATE)).last().unwrap()["kind"],
        "COMMIT"
    );
    candle_wal::recover_all(root).unwrap();
    assert_applied(&data, &handle, COORDINATE);
    let before = tree_bytes(data.path());
    candle_wal::recover_all(root).unwrap();
    assert_eq!(before, tree_bytes(data.path()));
    assert_eq!(csv, fs::read(data.path().join(COORDINATE)).unwrap());
}

#[test]
fn inc_wal_existing_permit_cannot_write_after_unknown_activation() {
    let (data, handle) = pending();
    let permit = handle.try_new_write().unwrap();
    let new_rows = rows(&data, COORDINATE, DAY + 2 * 86_400);
    handle.block_startup_writes("ACTIVE publication durability unknown".into());
    let before = tree_bytes(data.path());
    assert!(candle_wal::recover_all(data.path().to_str().unwrap()).is_err());
    assert!(candle_wal::commit_new(
        &permit,
        data.path().to_str().unwrap(),
        &data.path().join(COORDINATE),
        &new_rows
    )
    .is_err());
    assert_eq!(before, tree_bytes(data.path()));
}

#[test]
fn inc_wal_recovery_and_writer_share_csv_lock_without_receipt_regression() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let newer = rows(&data, COORDINATE, DAY + 2 * 86_400);
    let path = data.path().join(COORDINATE);
    let lock = crate::backfill_util::file_lock(&path);
    let permit = handle.try_runtime_write().unwrap();
    let csv = lock.try_lock().unwrap();
    let before = tree_bytes(data.path());
    std::thread::scope(|scope| {
        let attempt = scope.spawn(|| candle_wal::recover_all(root));
        attempt.join().unwrap().unwrap();
        assert_eq!(
            handle.recovery_status()["pending_reasons"]["writer_busy"],
            1
        );
    });
    assert_eq!(before, tree_bytes(data.path()));
    candle_wal::merge_runtime(
        &permit,
        root,
        &path,
        &newer,
        "D",
        candle_wal::MergeMode::Upsert,
    )
    .unwrap();
    drop((csv, permit));
    assert_applied(&data, &handle, COORDINATE);
    let before = tree_bytes(data.path());
    candle_wal::recover_all(root).unwrap();
    assert_eq!(before, tree_bytes(data.path()));
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 2);
}

#[test]
fn inc_wal_redo_respects_transient_budget_then_recovers() {
    let (data, handle) = pending();
    let ticket = handle
        .transient
        .reserve(handle.caps.max_hot_transient_bytes - 1024)
        .unwrap();
    let before = tree_bytes(data.path());
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 1);
    assert!(!candle_wal::is_committed(
        data.path().to_str().unwrap(),
        COORDINATE
    ).unwrap());
    assert_eq!(before, tree_bytes(data.path()));
    drop(ticket);
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_applied(&data, &handle, COORDINATE);
    assert_eq!(handle.memory_usage().1, 0);
}

#[test]
fn inc_wal_r1_parser_contention_is_transient_after_commit() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let path = data.path().join(COORDINATE);
    assert!(crate::candle_csv::read(&path).is_err());
    // Synthetic writer setup inspects retained bytes, not a consuming reader.
    let rows = fs::read_to_string(&path).unwrap().lines()
        .map(Row::parse).collect::<anyhow::Result<Vec<_>>>().unwrap();
    let (tx, new_sha) = candle_wal::test_committed_receipt(root, COORDINATE);
    let permit = handle.try_new_write().unwrap();
    let before = tree_bytes(data.path());
    let parser = handle.parse.lock().unwrap();
    let error =
        writer::apply_wal_rows(root, COORDINATE, &rows, None, &tx, &new_sha, &permit).unwrap_err();
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    assert_eq!(error.detail, "parser occupied");
    assert_eq!(before, tree_bytes(data.path()));
    drop((parser, permit));
    candle_wal::recover_all(root).unwrap();
    assert_applied(&data, &handle, COORDINATE);
}

#[test]
fn inc_wal_redo_succeeds_without_calendar_and_preserves_candle_values() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let expected = rows(&data, COORDINATE, DAY + 86_400);
    fs::remove_file(data.path().join("shared/market-calendar/market-ledger.json")).unwrap();
    candle_wal::recover_all(root).unwrap();
    assert_applied(&data, &handle, COORDINATE);
    let actual = fs::read_to_string(data.path().join(COORDINATE)).unwrap()
        .lines().map(Row::parse).collect::<anyhow::Result<Vec<_>>>().unwrap();
    assert_eq!(actual, expected);
    let view = handle.try_read_view().unwrap();
    let coordinate = view.coordinate(COORDINATE).unwrap();
    let day = &coordinate.envelope.logical.dates[0];
    assert_eq!(day.calendar_proof_id, "");
    assert_eq!(day.state, crate::data_integrity_ledger::SeriesDateState::Complete);
}

#[test]
fn inc_wal_startup_continues_other_coordinates_after_evidence_conflict() {
    let (data, handle) = pending();
    let c = "candle-store/us/1m/NFLX.csv";
    let initial = rows(&data, c, DAY + 14 * 3600);
    commit(&data, &handle, c, &initial).unwrap();
    stage_pending(&data, c, &rows(&data, c, DAY + 86_400 + 14 * 3600));
    write(data.path().join(COORDINATE), b"conflicting CSV");
    let root = data.path().to_str().unwrap();
    candle_wal::recover_all(root).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 1);
    assert_applied(&data, &handle, c);
    assert_eq!(
        records(&wal(&data, COORDINATE)).last().unwrap()["kind"],
        "COMMIT"
    );
}

#[test]
fn inc_wal_settled_failure_retries_bound_receipt_before_applied() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let (tx, _) = candle_wal::test_committed_receipt(root, COORDINATE);
    let settled = data
        .path()
        .join(format!("candle-ingestion/wal/{tx}.settled.json"));
    fs::create_dir(&settled).unwrap();
    candle_wal::recover_all(root).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 1);
    assert_eq!(
        records(&wal(&data, COORDINATE)).last().unwrap()["kind"],
        "COMMIT"
    );
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    fs::remove_dir(&settled).unwrap();
    candle_wal::recover_all(root).unwrap();
    assert_applied(&data, &handle, COORDINATE);
}

fn utc(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text)
        .unwrap()
        .timestamp()
}
fn weekday_calendar(data: &Temp, start: &str) {
    use chrono::Datelike;
    let path = data
        .path()
        .join("shared/market-calendar/market-ledger.json");
    let mut calendar: crate::data_integrity_ledger::MarketCalendarLedger =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    calendar.entries.retain(|e| {
        chrono::NaiveDate::parse_from_str(&e.date, "%Y%m%d")
            .unwrap()
            .weekday()
            .number_from_monday()
            <= 5
    });
    let mut first = calendar
        .entries
        .iter()
        .find(|e| e.market == "us")
        .unwrap()
        .clone();
    first.date = start.into();
    first.proof.proof_id = format!("fixture-start:{start}");
    calendar.entries.push(first);
    write(path, &serde_json::to_vec(&calendar).unwrap());
}
fn shared_proof_rows(data: &Temp, c: &str, timestamps: impl Iterator<Item = i64>) -> Vec<Row> {
    let candles: Vec<_> = timestamps
        .map(|ts| crate::candle::Candle::new(ts, 100.0, 101.0, 99.0, 100.5, 10.0))
        .collect();
    crate::candle_provenance::attribute_with(
        data.path().to_str().unwrap(),
        c,
        &candles,
        if c.contains("/1m/") { "1m" } else { "D" },
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "inc-fixture".into(),
            raw_response: "{\"fixture\":\"shared-proof\"}".into(),
            response_hash: sha(b"{\"fixture\":\"shared-proof\"}"),
            request_hash: sha(c.as_bytes()),
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap()
}

#[test]
fn inc_wal_sha_only_divergence_refused() {
    let (data, handle) = empty_store();
    let both = shared_proof_rows(&data, COORDINATE, [DAY, DAY + 86_400].into_iter());
    assert_eq!(both[0].proof_id, both[1].proof_id);
    commit(&data, &handle, COORDINATE, &both).unwrap();
    let image = fs::read(data.path().join(COORDINATE)).unwrap();
    stage_pending(&data, COORDINATE, &both[..1]);
    write(data.path().join(COORDINATE), &image);
    crate::candle_provenance::verify(data.path().to_str().unwrap(), COORDINATE, &both).unwrap();
    let before = tree_bytes(data.path());
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 1);
    assert_eq!(before, tree_bytes(data.path()));
}

#[test]
fn inc_wal_new_and_existing_pressure_rejected_before_any_wal_mutation() {
    for new in [true, false] {
        for pressure in ["slots", "parser", "metadata"] {
            let (data, handle) = empty_store();
            if !new {
                commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
            }
            let next = rows(&data, COORDINATE, DAY + 86_400);
            let permit = handle.try_new_write().unwrap();
            let slots = (pressure == "slots").then(|| {
                (0..handle.caps.hot_projection_concurrency)
                    .map(|_| permit.begin_hot_projection().unwrap())
                    .collect::<Vec<_>>()
            });
            let parser = (pressure == "parser").then(|| handle.parse.lock().unwrap());
            let metadata =
                (pressure == "metadata").then(|| handle.metadata_publication.lock().unwrap());
            let before = tree_bytes(data.path());
            let result = candle_wal::commit_new(
                &permit,
                data.path().to_str().unwrap(),
                &data.path().join(COORDINATE),
                &next,
            );
            if pressure == "metadata" && !new {
                result.unwrap(); // Date-only updates do not take this mutex.
            } else {
                assert_eq!(
                    result
                        .unwrap_err()
                        .downcast_ref::<StoreError>()
                        .unwrap()
                        .kind,
                    ErrorKind::GenerationBusy
                );
                assert_eq!(before, tree_bytes(data.path()), "{new}/{pressure}");
            }
            drop((metadata, parser, slots, permit));
            candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
            commit(&data, &handle, COORDINATE, &next).unwrap();
            assert_applied(&data, &handle, COORDINATE);
        }
    }
}

#[test]
fn inc_wal_r7_calendar_boundaries_and_preflight_fail_closed() {
    use crate::data_integrity_ledger::{
        CALENDAR_BEFORE_COVERAGE, US_MINUTE_WEEKEND_CALENDAR_UNAVAILABLE,
    };
    for (tf, timestamp, start, _expected) in [
        (
            "D",
            "2011-01-03T00:00:00Z",
            "20120103",
            Some(CALENDAR_BEFORE_COVERAGE),
        ),
        (
            "D",
            "2012-01-03T00:00:00Z",
            "20120103",
            Some("fixture-start:20120103"),
        ),
        ("D", "2012-01-04T00:00:00Z", "20120103", None),
        // Same input changes class when coverage moves: no hardcoded 2012.
        ("D", "2011-01-03T00:00:00Z", "20100104", None),
        (
            "1m",
            "2026-07-20T00:30:00Z",
            "20120103",
            Some(US_MINUTE_WEEKEND_CALENDAR_UNAVAILABLE),
        ),
        (
            "1m",
            "2026-01-05T01:30:00Z",
            "20120103",
            Some(US_MINUTE_WEEKEND_CALENDAR_UNAVAILABLE),
        ),
        (
            "1m",
            "2026-07-18T04:30:00Z",
            "20120103",
            Some(US_MINUTE_WEEKEND_CALENDAR_UNAVAILABLE),
        ),
        // UTC Saturday is still Friday ET; UTC Monday after 04:00 is Monday ET.
        ("1m", "2026-07-18T00:30:00Z", "20120103", None),
        ("1m", "2026-07-20T04:30:00Z", "20120103", None),
        ("D", "2026-07-19T00:00:00Z", "20120103", None),
    ] {
        let (data, handle) = empty_store();
        weekday_calendar(&data, start);
        let c = format!("candle-store/us/{tf}/BOUND.csv");
        let input = rows(&data, &c, utc(timestamp));
        let result = commit(&data, &handle, &c, &input);
        result.unwrap();
        assert_applied(&data, &handle, &c);
        let view = handle.try_read_view().unwrap();
        assert_eq!(view.coordinate(&c).unwrap().envelope.logical.dates[0].calendar_proof_id, "");
    }
    for mode in [
        "missing-date",
        "empty-proof",
        "empty-calendar",
        "load-failure",
        "confirmed-weekend-empty-proof",
    ] {
        let (data, handle) = empty_store();
        let c = "candle-store/us/1m/FAIL.csv";
        weekday_calendar(&data, "20120103");
        let ts = if mode == "confirmed-weekend-empty-proof" {
            utc("2026-07-20T00:30:00Z")
        } else {
            DAY + 86_400 + 14 * 3600
        };
        let input = rows(&data, c, ts);
        let path = data
            .path()
            .join("shared/market-calendar/market-ledger.json");
        match mode {
            "load-failure" => write(path, b"not-json"),
            "confirmed-weekend-empty-proof" => {
                let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                let mut weekend = doc["entries"][0].clone();
                weekend["market"] = "us".into();
                weekend["venue"] = "regular".into();
                weekend["date"] = "20260719".into();
                weekend["state"] = "confirmed_open".into();
                weekend["proof"]["proof_id"] = "".into();
                doc["entries"].as_array_mut().unwrap().push(weekend);
                write(path, &serde_json::to_vec(&doc).unwrap());
            }
            "empty-proof" => omit_test_calendar_proof(data.path(), "20260903", "empty-id"),
            _ => omit_test_calendar_proof(data.path(), "20260903", mode),
        }
        commit(&data, &handle, c, &input).unwrap();
        assert_applied(&data, &handle, c);
    }
}

fn calendar_entry(data: &Temp, date: &str, state: &str, proof: &str) {
    let path = data
        .path()
        .join("shared/market-calendar/market-ledger.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let entries = doc["entries"].as_array_mut().unwrap();
    let mut entry = entries
        .iter()
        .find(|e| e["market"] == "us" && e["venue"] == "regular")
        .unwrap()
        .clone();
    entries.retain(|e| !(e["market"] == "us" && e["venue"] == "regular" && e["date"] == date));
    entry["date"] = date.into();
    entry["state"] = state.into();
    entry["proof"]["proof_id"] = proof.into();
    entries.push(entry);
    write(path, &serde_json::to_vec(&doc).unwrap());
}

fn mixed_weekend_calendar(data: &Temp) {
    weekday_calendar(data, "20120103");
    // Synthetic calendar with the six reported unverified weekend dates.
    // Both empty and nonempty IDs must yield the explicit unavailable marker.
    for date in [
        "20260905", "20260906", "20260912", "20260913", "20260919", "20260920",
    ] {
        calendar_entry(
            data,
            date,
            "unverified",
            if date == "20260906" {
                ""
            } else {
                "unverified-proof"
            },
        );
    }
}

#[test]
fn inc_wal_r10_weekend_uses_only_same_date_confirmed_proof() {
    for state in [
        "unverified",
        "rule_projected_open",
        "rule_projected_closed",
        "confirmed_open",
        "confirmed_closed",
    ] {
        for proof in ["", "same-date-proof"] {
            let (data, handle) = empty_store();
            mixed_weekend_calendar(&data);
            // Even a confirmed *other* weekend must not disable this rule.
            calendar_entry(&data, "20260905", "confirmed_open", "other-date-proof");
            calendar_entry(&data, "20260719", state, proof);
            let c = "candle-store/us/1m/CONFIRMED.csv";
            let input = rows(&data, c, utc("2026-07-20T00:30:00Z"));
            commit(&data, &handle, c, &input).unwrap();
                assert_applied(&data, &handle, c);
                let view = handle.try_read_view().unwrap();
                let coordinate = view.coordinate(c).unwrap();
                let day = coordinate
                    .envelope
                    .logical
                    .dates
                    .iter()
                    .find(|d| d.trading_date == "20260719")
                    .unwrap();
                assert_eq!(
                    day.calendar_proof_id,
                    "",
                    "{state}/{proof}"
                );
            }
    }
}

#[test]
fn inc_wal_r11_mixed_weekend_calendar_four_coordinates_redo_ready_and_write() {
    // Each reported coordinate contains its July Sunday (entry absent), plus
    // September Sundays with an empty/nonempty unverified ID on that date.
    for recovery in ["startup", "access"] {
        let (data, handle) = empty_store();
        mixed_weekend_calendar(&data);
        let root = data.path().to_str().unwrap();
        let calendar_path = data
            .path()
            .join("shared/market-calendar/market-ledger.json");
        let calendar_before = fs::read(&calendar_path).unwrap();
        let mut cases = Vec::new();
        for (symbol, ts, july_date) in [
            ("NFLX", "2026-07-20T00:30:00Z", "20260719"),
            ("INTC", "2026-07-20T00:30:00Z", "20260719"),
            ("COST", "2026-07-27T00:30:00Z", "20260726"),
            ("FLEX", "2026-07-27T00:30:00Z", "20260726"),
        ] {
            let c = format!("candle-store/us/1m/{symbol}.csv");
            commit(&data, &handle, &c, &rows(&data, &c, DAY + 14 * 3600)).unwrap();
            let prior_tx = candle_wal::test_committed_receipt(root, &c).0;
            let input = shared_proof_rows(
                &data,
                &c,
                [
                    utc(ts),
                    utc("2026-09-07T00:30:00Z"),
                    utc("2026-09-14T00:30:00Z"),
                ]
                .into_iter(),
            );
            stage_pending(&data, &c, &input);
            let pending_tx = candle_wal::test_committed_receipt(root, &c).0;
            assert_ne!(prior_tx, pending_tx);
            {
                let view = handle.try_read_view().unwrap();
                let coord = view.coordinate(&c).unwrap();
                assert_eq!(
                    coord.envelope.projection_receipt.as_ref().unwrap().tx_id,
                    prior_tx
                );
            }
            let csv = fs::read(data.path().join(&c)).unwrap();
            assert!(!candle_wal::is_committed(root, &c).unwrap());
            cases.push((c, input, csv, pending_tx, july_date));
        }
        drop(handle);
        let mut startup = Startup::acquire(root);
        if recovery == "startup" {
            startup.error = candle_wal::recover_all(root).err().map(|e| e.to_string());
        } else {
            for (c, input, _, pending_tx, _) in &cases {
                // A new write first repairs the pending tx, then preflights
                // and commits the same canonical image without rejecting it.
                commit(&data, startup.owner.as_ref().unwrap(), c, input).unwrap();
                let journal = records(&wal(&data, c));
                let applied = journal
                    .iter()
                    .position(|r| r["kind"] == "APPLIED" && r["tx_id"] == *pending_tx)
                    .unwrap();
                assert_eq!(journal[applied + 1]["kind"], "PREPARE");
            }
            startup.error = candle_wal::recover_all(root).err().map(|e| e.to_string());
        }
        assert_eq!(
            startup.readiness()["ready"],
            true,
            "{recovery}: {:?}",
            startup.error
        );
        let handle = startup.owner.as_ref().unwrap();
        for (c, input, csv, _, july_date) in &cases {
            assert_applied(&data, handle, c);
            assert_eq!(*csv, fs::read(data.path().join(c)).unwrap());
            {
                let view = handle.try_read_view().unwrap();
                let coordinate = view.coordinate(c).unwrap();
                for date in [*july_date, "20260906", "20260913"] {
                    let day = coordinate
                        .envelope
                        .logical
                        .dates
                        .iter()
                        .find(|d| d.trading_date == date)
                        .unwrap();
                    assert_eq!(day.calendar_proof_id, "", "{recovery}/{c}/{date}");
                }
            }
            // Startup path also proves subsequent normal writes pass preflight.
            commit(&data, handle, c, input).unwrap();
            assert_applied(&data, handle, c);
            assert_eq!(*csv, fs::read(data.path().join(c)).unwrap());
        }
        assert_eq!(calendar_before, fs::read(calendar_path).unwrap());
        let before = tree_bytes(data.path());
        drop(startup);
        let mut restarted = Startup::acquire(root);
        restarted.error = candle_wal::recover_all(root).err().map(|e| e.to_string());
        assert_eq!(restarted.readiness()["ready"], true);
        assert_eq!(
            before,
            tree_bytes(data.path()),
            "repeated restart is idempotent"
        );
    }
}

#[test]
fn inc_wal_r11_new_coordinate_weekend_writes_pass_preflight() {
    let (data, handle) = empty_store();
    mixed_weekend_calendar(&data);
    for (symbol, ts) in [
        ("ABSENT19", "2026-07-20T00:30:00Z"),
        ("ABSENT26", "2026-07-27T00:30:00Z"),
        ("EMPTY", "2026-09-07T00:30:00Z"),
        ("NONEMPTY", "2026-09-14T00:30:00Z"),
    ] {
        let c = format!("candle-store/us/1m/{symbol}.csv");
        commit(&data, &handle, &c, &rows(&data, &c, utc(ts))).unwrap();
        assert_applied(&data, &handle, &c);
        let view = handle.try_read_view().unwrap();
        assert_eq!(
            view.coordinate(&c).unwrap().envelope.logical.dates[0].calendar_proof_id,
            ""
        );
    }
}

#[test]
fn inc_wal_r8_five_operational_shapes_redo_and_ready() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let cases = [
        ("D", "FEZ", "2011-01-03T00:00:00Z", "20110103"),
        ("1m", "NFLX", "2026-07-20T00:30:00Z", "20260719"),
        ("1m", "INTC", "2026-07-20T00:30:00Z", "20260719"),
        ("1m", "COST", "2026-07-27T00:30:00Z", "20260726"),
        ("1m", "FLEX", "2026-07-27T00:30:00Z", "20260726"),
    ];
    for (tf, symbol, timestamp, _) in cases {
        let c = format!("candle-store/us/{tf}/{symbol}.csv");
        commit(&data, &handle, &c, &rows(&data, &c, DAY + 14 * 3600)).unwrap();
        let mut next = rows(&data, &c, utc(timestamp));
        if tf == "D" {
            next[0].source = "legacy_unattributed".into();
            next[0].proof_id.clear();
            next[0].seal();
        }
        stage_pending(&data, &c, &next);
        assert!(!candle_wal::is_committed(data.path().to_str().unwrap(), &c).unwrap());
    }
    drop(handle);
    let mut startup = Startup::acquire(data.path().to_str().unwrap());
    let csv: Vec<_> = cases
        .iter()
        .map(|(tf, s, _, _)| fs::read(data.path().join(format!("candle-store/us/{tf}/{s}.csv"))))
        .collect();
    startup.error = candle_wal::recover_all(data.path().to_str().unwrap())
        .err()
        .map(|e| e.to_string());
    assert_eq!(startup.readiness()["ready"], true, "{:?}", startup.error);
    for (i, (tf, symbol, _, date)) in cases.iter().enumerate() {
        let c = format!("candle-store/us/{tf}/{symbol}.csv");
        let handle = startup.owner.as_ref().unwrap();
        assert_applied(&data, handle, &c);
        assert_eq!(
            csv[i].as_ref().unwrap(),
            &fs::read(data.path().join(&c)).unwrap()
        );
        let view = handle.try_read_view().unwrap();
        let coordinate = view.coordinate(&c).unwrap();
        assert_eq!(
            coordinate
                .envelope
                .logical
                .dates
                .iter()
                .find(|d| d.trading_date == *date)
                .unwrap()
                .calendar_proof_id,
            ""
        );
    }
    let before = tree_bytes(data.path());
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(before, tree_bytes(data.path()));
}

#[test]
fn inc_wal_36k_minute_redo_fits_128_mib() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let c = "candle-store/us/1m/LARGE.csv";
    commit(&data, &handle, c, &rows(&data, c, DAY + 14 * 3600)).unwrap();
    // 60 weekday sessions x 600 minutes; same provider proof shared by all rows.
    use chrono::Datelike;
    let start = utc("2026-07-20T00:00:00Z");
    let timestamps = (0..90)
        .filter(|d| {
            chrono::DateTime::from_timestamp(start + d * 86400, 0)
                .unwrap()
                .weekday()
                .number_from_monday()
                <= 5
        })
        .take(60)
        .flat_map(|d| (0..600).map(move |m| start + d * 86400 + m * 60));
    let input = shared_proof_rows(&data, c, timestamps);
    assert_eq!(input.len(), 36_000);
    // Calendar fixture covering every weekday in the generated range, leaving
    // Sunday ET overnight rows for the R7 marker.
    let path = data
        .path()
        .join("shared/market-calendar/market-ledger.json");
    let mut calendar: crate::data_integrity_ledger::MarketCalendarLedger =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let template = calendar
        .entries
        .iter()
        .find(|e| e.market == "us")
        .unwrap()
        .clone();
    for day in 0..90 {
        let date = chrono::DateTime::from_timestamp(start + day * 86400, 0).unwrap();
        let text = date.format("%Y%m%d").to_string();
        if date.weekday().number_from_monday() <= 5
            && !calendar
                .entries
                .iter()
                .any(|e| e.market == "us" && e.date == text)
        {
            let mut e = template.clone();
            e.date = text.clone();
            e.proof.proof_id = format!("large:{text}");
            calendar.entries.push(e);
        }
    }
    write(path, &serde_json::to_vec(&calendar).unwrap());
    stage_pending(&data, c, &input);
    let csv = fs::read(data.path().join(c)).unwrap();
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_applied(&data, &handle, c);
    let reserved = candle_wal::TEST_REDO_RESERVED_BYTES.with(|v| v.get());
    println!(
        "36k rows: csv_bytes={}, redo_reserved_bytes={}, cap={}",
        csv.len(),
        reserved,
        handle.caps.max_hot_transient_bytes
    );
    assert!(reserved > 0 && reserved <= 128 * 1024 * 1024);
    assert_eq!(csv, fs::read(data.path().join(c)).unwrap());
    assert_eq!(handle.memory_usage().1, 0);
}

#[test]
fn inc_wal_projection_caps_reject_before_prepare() {
    for new in [true, false] {
        let data = Temp::new();
        let caps = Caps {
            max_series: 1,
            max_coordinate_dates: 1,
            ..Caps::default()
        };
        let handle = StoreHandle::open_owner(data.path(), &caps, resolver()).unwrap();
        let mut ledger = logical();
        ledger.series.clear();
        materialize(&data, 1, &ledger);
        commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
        let c = if new {
            "candle-store/us/D/SECOND.csv"
        } else {
            COORDINATE
        };
        let input = shared_proof_rows(&data, c, [DAY, DAY + 86_400].into_iter());
        let before = tree_bytes(data.path());
        assert_eq!(
            commit(&data, &handle, c, &input)
                .unwrap_err()
                .downcast_ref::<StoreError>()
                .unwrap()
                .kind,
            ErrorKind::CapacityExceeded
        );
        assert_eq!(before, tree_bytes(data.path()));
        candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    }
}

#[test]
fn inc_wal_prepared_projection_holds_slot_and_does_not_reload_calendar_or_parser() {
    for new in [true, false] {
        let (data, handle) = empty_store();
        if !new {
            commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
        }
        let input = rows(&data, COORDINATE, DAY + 86_400);
        let permit = handle.try_new_write().unwrap();
        let mut parser = None;
        let mut extra_slots = Vec::new();
        writer::with_wal_projection(
            data.path().to_str().unwrap(),
            COORDINATE,
            &input,
            None,
            "prepared-fixture",
            &new_sha('a'),
            &permit,
            None,
            || {
                // This callback is the boundary where commit_new writes PREPARE
                // and COMMIT. The reserved slot and prepared calendar decisions
                // must survive resource pressure after this point.
                for _ in 1..handle.caps.hot_projection_concurrency {
                    extra_slots.push(permit.begin_hot_projection().unwrap());
                }
                assert!(permit.begin_hot_projection().is_err());
                parser = Some(handle.parse.lock().unwrap());
                fs::remove_file(
                    data.path()
                        .join("shared/market-calendar/market-ledger.json"),
                )
                .unwrap();
                Ok(())
            },
        )
        .unwrap();
        drop((parser, extra_slots, permit));
        let view = handle.try_read_view().unwrap();
        assert_eq!(
            view.coordinate(COORDINATE)
                .unwrap()
                .envelope
                .projection_receipt
                .as_ref()
                .unwrap()
                .tx_id,
            "prepared-fixture"
        );
    }
}

fn wf2_startup(handle: &Arc<StoreHandle>) -> Startup {
    Startup {
        owner: Some(handle.clone()),
        error: None,
    }
}

#[tokio::test]
async fn wf2_isolated_coordinate_ready_and_other_coordinate_progresses() {
    let (data, handle) = pending();
    let healthy = "candle-store/us/D/HEALTHY.csv";
    commit(&data, &handle, healthy, &rows(&data, healthy, DAY)).unwrap();
    write(data.path().join(COORDINATE), b"conflicting CSV");
    let root = data.path().to_str().unwrap();
    candle_wal::recover_all(root).unwrap();
    let startup = wf2_startup(&handle);
    assert_eq!(startup.readiness()["pending_count"], 1);
    assert_eq!(
        startup.readiness()["pending_reasons"]["evidence_conflict"],
        1
    );
    let response =
        crate::health_ready_response(serde_json::json!({"status":"ready"}), &startup);
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 8192)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["status"], "ready");
    assert_eq!(body["series_ledger"]["pending_count"], 1);
    assert_eq!(
        crate::health_ready_response(serde_json::json!({"status":"ready", "temporary_order_policy":{"supported":false}}), &startup)
            .status(),
        axum::http::StatusCode::OK
    );
    let before = fs::read(wal(&data, COORDINATE)).unwrap();
    assert!(commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).is_err());
    assert_eq!(before, fs::read(wal(&data, COORDINATE)).unwrap());
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    assert!(
        crate::us_candle_store::committed_target_proofs(root, "D", "FEP", "2026-09-03").is_err()
    );
    commit(&data, &handle, healthy, &rows(&data, healthy, DAY + 86400)).unwrap();
    assert!(candle_wal::is_committed(root, healthy).unwrap());
    assert!(
        !crate::us_candle_store::committed_target_proofs(root, "D", "HEALTHY", "2026-09-03")
            .unwrap()
            .is_empty()
    );
    assert_eq!(startup.readiness()["ready"], true);
}

#[test]
fn wf2_bound_receipt_unapplied_blocks_completion_until_access_redo() {
    let (data, handle) = pending();
    let root = data.path().to_str().unwrap();
    let (tx, _) = candle_wal::test_committed_receipt(root, COORDINATE);
    let settled = data
        .path()
        .join(format!("candle-ingestion/wal/{tx}.settled.json"));
    fs::create_dir(&settled).unwrap();
    candle_wal::recover_all(root).unwrap();
    let view = handle.try_read_view().unwrap();
    assert_eq!(
        view.coordinate(COORDINATE).unwrap().receipt_binding,
        reader::ReceiptBinding::Bound
    );
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 1);
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    assert!(
        crate::us_candle_store::committed_target_proofs(root, "D", "FEP", "2026-09-03").is_err()
    );
    let before = fs::read(wal(&data, COORDINATE)).unwrap();
    assert!(commit(
        &data,
        &handle,
        COORDINATE,
        &rows(&data, COORDINATE, DAY + 86400)
    )
    .is_err());
    assert_eq!(before, fs::read(wal(&data, COORDINATE)).unwrap());
    fs::remove_dir(&settled).unwrap();
    commit(
        &data,
        &handle,
        COORDINATE,
        &rows(&data, COORDINATE, DAY + 86400),
    )
    .unwrap();
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
    assert_eq!(
        wf2_startup(&handle).readiness()["pending_reasons"],
        serde_json::json!({})
    );
    assert!(candle_wal::is_committed(root, COORDINATE).unwrap());
    assert!(
        !crate::us_candle_store::committed_target_proofs(root, "D", "FEP", "2026-09-03")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn wf2_runtime_pending_and_global_active_fsync_are_live_health_state() {
    for active in [false, true] {
        let (data, handle) = empty_store();
        if !active {
            commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
        }
        let startup = wf2_startup(&handle);
        assert_eq!(startup.readiness()["pending_count"], 0);
        paths::WRITE_FAULT.with(|f| {
            *f.borrow_mut() = Some((
                "parent_fsync".into(),
                if active {
                    "ACTIVE.json".into()
                } else {
                    paths::payload_ref(&epoch(), COORDINATE)
                },
            ))
        });
        assert!(commit(
            &data,
            &handle,
            COORDINATE,
            &rows(&data, COORDINATE, DAY + 86400)
        )
        .is_err());
        paths::WRITE_FAULT.with(|f| *f.borrow_mut() = None);
        assert_eq!(startup.readiness()["pending_count"], 1);
        if active {
            assert!(candle_wal::is_committed(
                data.path().to_str().unwrap(),
                COORDINATE
            )
            .is_err());
        } else {
            assert!(!candle_wal::is_committed(
                data.path().to_str().unwrap(),
                COORDINATE
            )
            .unwrap());
        }
        if active {
            // A readable ACTIVE cannot certify publication durability.
            assert!(handle.try_read_view().is_ok());
            assert_eq!(startup.readiness()["ready"], false);
            assert_eq!(startup.readiness()["failure_scope"], "global_trust");
            assert!(handle.try_new_write().is_err());
            assert_eq!(
                crate::health_ready_response(serde_json::json!({"status":"ready"}), &startup)
                    .status(),
                axum::http::StatusCode::SERVICE_UNAVAILABLE
            );
        } else {
            assert_eq!(startup.readiness()["ready"], true);
            commit(
                &data,
                &handle,
                COORDINATE,
                &rows(&data, COORDINATE, DAY + 86400),
            )
            .unwrap();
            assert_eq!(startup.readiness()["pending_count"], 0);
        }
    }
}

#[test]
fn wf2_unresolved_descriptor_page_and_global_trust_fail_closed() {
    for mode in [
        "descriptor_missing",
        "descriptor_mismatch",
        "descriptor_record",
        "descriptor_utf8",
        "shared_page",
        "active",
        "root",
        "owner",
        "enumeration",
    ] {
        let (data, handle) = pending();
        let root = data.path().to_str().unwrap();
        let ns = data.path().join(paths::NAMESPACE);
        let view = handle.try_read_view().unwrap();
        match mode {
            "descriptor_record" => {
                let path = wal(&data, COORDINATE);
                let mut frames = records(&path);
                let prepare = frames.len() - 2;
                frames[prepare]["coordinate"] = "candle-store/us/D/OTHER.csv".into();
                write_records(&path, &frames);
            }
            "descriptor_missing" => {
                fs::remove_file(wal(&data, COORDINATE).with_extension("coordinate")).unwrap()
            }
            "descriptor_mismatch" => write(
                wal(&data, COORDINATE).with_extension("coordinate"),
                b"candle-store/us/D/OTHER.csv",
            ),
            "descriptor_utf8" => write(wal(&data, COORDINATE).with_extension("coordinate"), &[255]),
            "shared_page" => {
                let bucket = usize::from_str_radix(&sha(COORDINATE.as_bytes())[..2], 16).unwrap();
                write(ns.join(&view.root().unwrap().pages[bucket].path), b"{}");
            }
            "active" => write(ns.join("ACTIVE.json"), b"{}"),
            "root" => write(ns.join(&view.active().unwrap().metadata_root_ref), b"{}"),
            "owner" => write(ns.join("OWNER.json"), b"{}"),
            "enumeration" => {
                let dir = data.path().join("candle-ingestion/wal");
                fs::rename(&dir, data.path().join("preserved-wal")).unwrap();
                write(&dir, b"not a directory");
            }
            _ => unreachable!(),
        }
        drop(view);
        let before = tree_bytes(data.path());
        let mut startup = wf2_startup(&handle);
        if mode == "descriptor_record" {
            candle_wal::recover_all(root).unwrap();
            assert_eq!(startup.readiness()["ready"], true);
            assert_eq!(startup.readiness()["pending_count"], 1);
            assert!(!candle_wal::readable(&data.path().join(COORDINATE)));
            assert!(commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).is_err());
            assert_eq!(before, tree_bytes(data.path()));
            let healthy = "candle-store/us/D/HEALTHY.csv";
            let input = rows(&data, healthy, DAY);
            commit(&data, &handle, healthy, &input).unwrap();
            assert_eq!(crate::candle_csv::read(&data.path().join(healthy)).unwrap(), input);
            continue;
        }
        let error = candle_wal::recover_all(root).unwrap_err();
        // Actual EngineState also records failures that occur before the new-WAL scan.
        handle.block_startup_writes(format!("{error:#}"));
        startup.error = Some(format!("{error:#}"));
        assert_eq!(startup.readiness()["ready"], false, "{mode}");
        let scope = if mode.starts_with("descriptor") || mode == "shared_page" {
            "scope_unresolved"
        } else {
            "global_trust"
        };
        assert_eq!(startup.readiness()["failure_scope"], scope, "{mode}");
        assert!(handle.try_new_write().is_err(), "{mode}");
        assert_eq!(startup.readiness()["pending_count"], 0, "{mode}");
        assert_eq!(before, tree_bytes(data.path()), "{mode}");
    }
}

#[test]
fn wf2_runtime_descriptor_and_page_damage_latch_global_failure() {
    for mode in ["descriptor", "shared_page"] {
        let (data, handle) = empty_store();
        let other = "candle-store/us/D/OTHER.csv";
        commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
        commit(&data, &handle, other, &rows(&data, other, DAY)).unwrap();
        let startup = wf2_startup(&handle);
        assert_eq!(startup.readiness()["ready"], true, "{mode}");
        let input = rows(&data, COORDINATE, DAY + 86_400);
        let other_input = rows(&data, other, DAY + 86_400);
        let permit = handle.try_new_write().unwrap();
        // Pin the valid page first: access recovery must revalidate disk state.
        assert!(permit.view().metadata_entry(COORDINATE).unwrap().is_some());
        let damaged = if mode == "descriptor" {
            wal(&data, COORDINATE).with_extension("coordinate")
        } else {
            let bucket = usize::from_str_radix(&sha(COORDINATE.as_bytes())[..2], 16).unwrap();
            data.path()
                .join(paths::NAMESPACE)
                .join(&permit.view().root().unwrap().pages[bucket].path)
        };
        let original = fs::read(&damaged).unwrap();
        write(
            &damaged,
            if mode == "descriptor" {
                other.as_bytes()
            } else {
                b"{}"
            },
        );
        assert!(handle.check_startup_write().is_ok(), "{mode}");
        let before = tree_bytes(data.path());
        let path = data.path().join(COORDINATE);
        let lock = crate::backfill_util::file_lock(&path);
        let csv = lock.try_lock().unwrap();
        // No startup recovery or manual block: only the runtime write discovers it.
        let error = candle_wal::commit_new(&permit, data.path().to_str().unwrap(), &path, &input)
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("recovery_scope_unresolved"),
            "{mode}: {error:#}"
        );
        assert!(handle.check_startup_write().is_err(), "{mode}: {error:#}");
        drop((csv, permit));
        let readiness = startup.readiness();
        assert_eq!(readiness["ready"], false, "{mode}");
        assert_eq!(readiness["failure_scope"], "scope_unresolved", "{mode}");
        assert!(
            commit(&data, &handle, other, &other_input).is_err(),
            "{mode}"
        );
        assert_eq!(before, tree_bytes(data.path()), "{mode}: no new PREPARE");
        // Repairing the bytes alone must not silently clear the admission latch.
        write(&damaged, &original);
        assert!(handle.check_startup_write().is_err(), "{mode}");
        assert_eq!(startup.readiness()["ready"], false, "{mode}");
    }
}

#[test]
fn wf2_unpublished_coordinate_is_pending_without_sidecar() {
    let (data, handle) = pending();
    // Keep the bound WAL/descriptor/canonical; restore a valid empty metadata snapshot.
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 20, &ledger);
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(wf2_startup(&handle).readiness()["ready"], true);
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 1);
    assert!(commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).is_err());
    assert!(!candle_wal::is_committed(
        data.path().to_str().unwrap(),
        COORDINATE
    ).unwrap());
}

#[test]
fn wf2_transient_budget_rejects_only_current_write() {
    let (data, handle) = empty_store();
    let other = "candle-store/us/D/OTHER.csv";
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    commit(&data, &handle, other, &rows(&data, other, DAY)).unwrap();
    let startup = wf2_startup(&handle);
    let permit = handle.try_new_write().unwrap();
    let path = data.path().join(COORDINATE);
    let lock = crate::backfill_util::file_lock(&path);
    let csv = lock.try_lock().unwrap();
    let input = rows(&data, COORDINATE, DAY + 86_400);
    let before = tree_bytes(data.path());
    let remaining = handle.caps.max_hot_transient_bytes - handle.memory_usage().1;
    let ticket = handle.transient.reserve(remaining).unwrap();
    let error =
        candle_wal::commit_new(&permit, data.path().to_str().unwrap(), &path, &input).unwrap_err();
    assert_eq!(
        error.downcast_ref::<StoreError>().unwrap().kind,
        ErrorKind::CapacityExceeded
    );
    assert!(format!("{error:#}").contains("WAL descriptor"), "{error:#}");
    // Even while the budget is full, admission/readiness must not be latched off.
    assert!(handle.check_startup_write().is_ok(), "{error:#}");
    assert_eq!(startup.readiness()["ready"], true);
    assert_eq!(
        before,
        tree_bytes(data.path()),
        "no new PREPARE on rejection"
    );
    drop((ticket, csv, permit));
    assert_eq!(startup.readiness()["ready"], true);
    commit(&data, &handle, other, &rows(&data, other, DAY + 86_400)).unwrap();
    commit(&data, &handle, COORDINATE, &input).unwrap();
    assert!(candle_wal::is_committed(
        data.path().to_str().unwrap(),
        other
    ).unwrap());
    assert_eq!(startup.readiness()["pending_count"], 0);
}

#[test]
fn wf2_concurrent_readiness_and_400_writes_do_not_latch_global_failure() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let (data, handle) = empty_store();
    let other = "candle-store/us/D/OTHER.csv";
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    commit(&data, &handle, other, &rows(&data, other, DAY)).unwrap();
    let stop = AtomicBool::new(false);
    let polls = AtomicUsize::new(0);
    let start = std::sync::Barrier::new(2);
    let mut blocked_at = None;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let startup = wf2_startup(&handle);
            let _ = startup.readiness();
            polls.fetch_add(1, Ordering::Relaxed);
            start.wait();
            while !stop.load(Ordering::Relaxed) {
                // Instantaneous parser-busy health failures (pre-existing N5)
                // are allowed; durable global admission loss is not.
                let _ = startup.readiness();
                let n = polls.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_micros(
                    300 + (n as u64 * 7919) % 700,
                ));
            }
        });
        start.wait();
        for i in 0..400 {
            // Parser contention may reject every attempt while polling runs.
            // Progress is checked deterministically after the poller joins.
            let _ = commit(
                &data,
                &handle,
                COORDINATE,
                &rows(&data, COORDINATE, DAY + (i % 2) * 86_400),
            );
            if blocked_at.is_none() && handle.check_startup_write().is_err() {
                blocked_at = Some(i);
            }
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert!(
        polls.load(Ordering::Relaxed) > 1,
        "must overlap actual readiness polls"
    );
    assert_eq!(
        blocked_at, None,
        "ordinary contention must not revoke global admission"
    );
    assert!(handle.check_startup_write().is_ok());
    assert_eq!(wf2_startup(&handle).readiness()["ready"], true);
    commit(&data, &handle, other, &rows(&data, other, DAY + 86_400)).unwrap();
    commit(
        &data,
        &handle,
        COORDINATE,
        &rows(&data, COORDINATE, DAY + 86_400),
    )
    .unwrap();
    assert!(candle_wal::is_committed(
        data.path().to_str().unwrap(),
        other
    ).unwrap());
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
}

#[test]
fn wf2_writer_busy_pending_blocks_observer_even_with_applied() {
    let (data, handle) = empty_store();
    let root = data.path().to_str().unwrap();
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    assert!(candle_wal::is_committed(root, COORDINATE).unwrap());
    let before = fs::read(wal(&data, COORDINATE)).unwrap();
    let lock = crate::backfill_util::file_lock(&data.path().join(COORDINATE));
    let csv = lock.try_lock().unwrap();
    candle_wal::recover_all(root).unwrap();
    assert_eq!(
        wf2_startup(&handle).readiness()["pending_reasons"]["writer_busy"],
        1
    );
    // The WAL already has APPLIED. Only the live pending gate rejects this
    // observer until an admitted recovery can establish coordinate health.
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    assert_eq!(before, fs::read(wal(&data, COORDINATE)).unwrap());
    drop(csv);
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    candle_wal::recover_all(root).unwrap();
    assert!(candle_wal::is_committed(root, COORDINATE).unwrap());
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
}

fn wf1_intent_dir(data: &Temp, c: &str) -> PathBuf {
    let tx = candle_wal::test_committed_receipt(data.path().to_str().unwrap(), c).0;
    data.path().join(paths::NAMESPACE).join(format!(
        "epochs/{}/publication-intents/{}/{}",
        epoch(),
        sha(c.as_bytes()),
        sha(tx.as_bytes())
    ))
}
fn wf1_failed_publication(
    data: &Temp,
    handle: &Arc<StoreHandle>,
    c: &str,
    stage: &str,
    target: &str,
) {
    let input = rows(data, c, DAY);
    paths::WRITE_FAULT.with(|f| *f.borrow_mut() = Some((stage.into(), target.into())));
    let error = commit(data, handle, c, &input).unwrap_err();
    paths::WRITE_FAULT.with(|f| *f.borrow_mut() = None);
    assert!(
        format!("{error:#}").contains("committed=true"),
        "{stage}:{target}: {error:#}"
    );
    assert_eq!(
        error.downcast_ref::<StoreError>().unwrap().kind,
        if stage == "parent_fsync" && target == "ACTIVE.json" {
            ErrorKind::UnknownActivation
        } else {
            ErrorKind::StorageUnavailable
        }
    );
    assert_eq!(records(&wal(data, c)).last().unwrap()["kind"], "COMMIT");
}
fn wf1_other(c: &str, same_bucket: bool) -> String {
    (0..100_000)
        .map(|i| format!("candle-store/us/D/WF{i:06}.csv"))
        .find(|v| v != c && ((sha(v.as_bytes())[..2] == sha(c.as_bytes())[..2]) == same_bucket))
        .unwrap()
}

#[test]
fn wf1_cleanup_refuses_pending_and_removes_applied_sidecars() {
    for already_visible in [false, true] {
        let (data, handle) = empty_store();
        let root = data.path().to_str().unwrap();
        wf1_failed_publication(
            &data,
            &handle,
            COORDINATE,
            "write",
            &paths::payload_ref(&epoch(), COORDINATE),
        );
        let (tx, new_sha) = candle_wal::test_committed_receipt(root, COORDINATE);
        if already_visible {
            let permit = handle.try_new_write().unwrap();
            writer::redo_new_coordinate(root, COORDINATE, &tx, &new_sha, &permit).unwrap();
            assert_eq!(
                records(&wal(&data, COORDINATE)).last().unwrap()["kind"],
                "COMMIT"
            );
        }
        let dir = wf1_intent_dir(&data, COORDINATE);
        let ns = data.path().join(paths::NAMESPACE);
        let reservation = ns.join(format!("epochs/{}/publication-generations/2.json", epoch()));
        let candidate = tree_bytes(&dir);
        let reserved = fs::read(&reservation).unwrap();
        let lock = crate::backfill_util::file_lock(&data.path().join(COORDINATE));
        let cleanup = || {
            let permit = handle.try_new_write().unwrap();
            let _csv = lock.try_lock().unwrap();
            writer::cleanup_settled_publication(root, COORDINATE, &tx, &permit, None).unwrap()
        };
        assert!(!cleanup());
        assert_eq!(tree_bytes(&dir), candidate);
        assert_eq!(fs::read(&reservation).unwrap(), reserved);

        candle_wal::recover_all(root).unwrap();
        assert_applied(&data, &handle, COORDINATE);
        assert_eq!(tree_bytes(&dir), candidate);
        assert!(cleanup());
        assert!(!dir.exists());
        assert!(!reservation.exists());
        assert!(!cleanup());
        candle_wal::recover_all(root).unwrap();
        assert!(candle_wal::is_committed(root, COORDINATE).unwrap());
        assert_eq!(wf2_startup(&handle).readiness()["ready"], true);
        assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
    }
}

#[test]
fn wf1_cleanup_before_prepare_reuses_generation() {
    let (data, handle) = empty_store();
    let root = data.path().to_str().unwrap();
    let input = rows(&data, COORDINATE, DAY);
    let body = input.iter().map(Row::encode).collect::<String>();
    let tx = "stop-before-prepare-cleanup";
    let permit = handle.try_new_write().unwrap();
    let lock = crate::backfill_util::file_lock(&data.path().join(COORDINATE));
    let csv = lock.try_lock().unwrap();
    let ns = data.path().join(paths::NAMESPACE);
    let dir = ns.join(format!(
        "epochs/{}/publication-intents/{}/{}",
        epoch(),
        sha(COORDINATE.as_bytes()),
        sha(tx.as_bytes()),
    ));
    let reservation = ns.join(format!("epochs/{}/publication-generations/2.json", epoch()));
    let error = writer::with_wal_projection(
        root,
        COORDINATE,
        &input,
        None,
        tx,
        &sha(body.as_bytes()),
        &permit,
        None,
        || {
            assert!(dir.join("intent.json").is_file());
            assert!(reservation.is_file());
            anyhow::bail!("stop before PREPARE")
        },
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "stop before PREPARE");
    assert!(!dir.exists());
    assert!(!reservation.exists());
    assert!(!wal(&data, COORDINATE).exists());
    drop((csv, permit));

    let other = wf1_other(COORDINATE, true);
    commit(&data, &handle, &other, &rows(&data, &other, DAY)).unwrap();
    assert_applied(&data, &handle, &other);
    assert_eq!(
        handle
            .try_read_view()
            .unwrap()
            .active()
            .unwrap()
            .metadata_generation,
        2
    );
    assert!(!wf1_intent_dir(&data, &other).exists());
    assert!(!reservation.exists());
}

#[test]
fn wf2_concurrent_new_coordinates_retry_metadata_and_preserve_same_bucket() {
    use std::{cell::Cell, sync::mpsc, time::Duration};
    let (data, handle) = empty_store();
    let other = wf1_other(COORDINATE, true);
    let a = rows(&data, COORDINATE, DAY);
    let b = rows(&data, &other, DAY);
    let (held, holding) = mpsc::channel();
    let (blocked, contention) = mpsc::channel();
    let (release_a, wait_a) = mpsc::channel();
    let (release_b, wait_b) = mpsc::channel();
    let timeout = Duration::from_secs(5);
    struct ReleaseB(mpsc::Sender<()>);
    impl Drop for ReleaseB {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    std::thread::scope(|scope| {
        let release_b = ReleaseB(release_b);
        let first = scope.spawn(|| {
            let waited = Cell::new(false);
            writer::TEST_METADATA_ATTEMPT.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move |acquired| {
                    if !waited.replace(true) {
                        assert!(acquired);
                        held.send(()).unwrap();
                        wait_a.recv_timeout(timeout).unwrap();
                    }
                }));
            });
            commit(&data, &handle, COORDINATE, &a)
        });
        holding.recv_timeout(timeout).unwrap();
        let second = scope.spawn(|| {
            let waited = Cell::new(false);
            writer::TEST_METADATA_ATTEMPT.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move |acquired| {
                    if !waited.replace(true) {
                        assert!(!acquired);
                        blocked.send(()).unwrap();
                        // Waits for the first commit's whole duration (fsyncs,
                        // load-dependent), so no fixed bound: the main thread's
                        // `ReleaseB` guard always releases it, even on panic.
                        wait_b.recv().unwrap();
                    }
                }));
            });
            commit(&data, &handle, &other, &b)
        });
        contention.recv_timeout(timeout).unwrap();
        release_a.send(()).unwrap();
        let first_result = first.join();
        drop(release_b);
        first_result.unwrap().unwrap();
        second.join().unwrap().unwrap();
    });
    assert_applied(&data, &handle, COORDINATE);
    assert_applied(&data, &handle, &other);
    let view = handle.try_read_view().unwrap();
    assert!(view.metadata_entry(COORDINATE).unwrap().is_some());
    assert!(view.metadata_entry(&other).unwrap().is_some());
}

// A concurrent Command spawn briefly inherits every open flock FD until exec,
// even with O_CLOEXEC. These restart cases drop and immediately reopen owners;
// create their stores after exec in an exact-test child so unrelated tests'
// subprocesses cannot temporarily retain their locks. Keep real fail-closed
// owner behavior and every case assertion, without sleeps or retries.
fn restart_case_in_child(name: &str) -> bool {
    let test = format!("series_ledger_store::tests::inc_wal::{name}");
    if std::env::var("SERIES_LEDGER_RESTART_CHILD").as_deref() == Ok(test.as_str()) {
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture", "--test-threads=1"])
        .env("SERIES_LEDGER_RESTART_CHILD", &test)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed; 0 failed;"),
        "isolated restart case {test} failed: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{stdout}");
    true
}

#[test]
fn wf1_publication_stage_failures_restart_and_durable_terminal() {
    if restart_case_in_child("wf1_publication_stage_failures_restart_and_durable_terminal") {
        return;
    }
    for target in [
        paths::payload_ref(&epoch(), COORDINATE),
        "metadata/pages/".into(),
        "metadata/roots/".into(),
        "ACTIVE.json".into(),
    ] {
        for stage in ["create", "write", "file_fsync", "rename", "parent_fsync"] {
            let (data, handle) = empty_store();
            wf1_failed_publication(&data, &handle, COORDINATE, stage, &target);
            let canonical = fs::read(data.path().join(COORDINATE)).unwrap();
            let candidate = tree_bytes(&wf1_intent_dir(&data, COORDINATE));
            if stage == "parent_fsync" && target == "ACTIVE.json" {
                assert_eq!(wf2_startup(&handle).readiness()["ready"], false);
                assert!(handle.try_new_write().is_err());
            }
            drop(handle);
            let handle = owner(&data);
            paths::READ_TRACE.with(|r| r.borrow_mut().clear());
            candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
            let pages = paths::READ_TRACE.with(|r| {
                r.borrow()
                    .iter()
                    .filter(|p| p.contains("metadata/pages/"))
                    .cloned()
                    .collect::<Vec<_>>()
            });
            assert!(
                pages.len() < 16,
                "{stage}:{target} scanned {} pages",
                pages.len()
            );
            assert!(pages
                .iter()
                .all(|p| p.contains(&format!("/pages/{}/", &sha(COORDINATE.as_bytes())[..2]))));
            println!(
                "WF1 redo {stage}:{target}: page_reads={}; reserved={}",
                pages.len(),
                candle_wal::TEST_REDO_RESERVED_BYTES.with(|v| v.get())
            );
            assert_applied(&data, &handle, COORDINATE);
            assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
            assert_eq!(fs::read(data.path().join(COORDINATE)).unwrap(), canonical);
            assert_eq!(tree_bytes(&wf1_intent_dir(&data, COORDINATE)), candidate);
            let before = tree_bytes(data.path());
            candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
            assert_eq!(tree_bytes(data.path()), before);
            assert_eq!(handle.memory_usage().1, 0);
        }
    }
}

#[test]
fn wf1_sidecar_interruption_and_before_prepare_never_publish() {
    for part in [
        "publication-generations/",
        "/payload.json",
        "/page.json",
        "/root.json",
        "/active.json",
        "/intent.json",
    ] {
        for stage in ["write", "rename", "parent_fsync"] {
            let (data, handle) = empty_store();
            let input = rows(&data, COORDINATE, DAY);
            let active = fs::read(data.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap();
            paths::WRITE_FAULT.with(|f| *f.borrow_mut() = Some((stage.into(), part.into())));
            let error = commit(&data, &handle, COORDINATE, &input).unwrap_err();
            paths::WRITE_FAULT.with(|f| *f.borrow_mut() = None);
            assert!(format!("{error:#}").contains("committed=false"));
            assert!(!wal(&data, COORDINATE).exists());
            assert!(!data.path().join(COORDINATE).exists());
            drop(handle);
            let handle = owner(&data);
            let before = tree_bytes(data.path());
            candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
            assert_eq!(tree_bytes(data.path()), before);
            assert_eq!(
                fs::read(data.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap(),
                active
            );
            assert_eq!(wf2_startup(&handle).readiness()["ready"], true);
            commit(&data, &handle, COORDINATE, &input).unwrap();
            assert_applied(&data, &handle, COORDINATE);
        }
    }
    let (data, handle) = empty_store();
    let permit = handle.try_new_write().unwrap();
    let input = rows(&data, COORDINATE, DAY);
    let body = input.iter().map(Row::encode).collect::<String>();
    let error = writer::with_wal_projection(
        data.path().to_str().unwrap(),
        COORDINATE,
        &input,
        None,
        "stop-before-prepare",
        &sha(body.as_bytes()),
        &permit,
        None,
        || anyhow::bail!("stop before PREPARE"),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "stop before PREPARE");
    assert!(!wal(&data, COORDINATE).exists());
    let before = tree_bytes(data.path());
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(tree_bytes(data.path()), before);
}

#[test]
fn wf1_missing_sidecar_keeps_absent_coordinate_diagnostic() {
    // Historical COMMIT without any first-publication sidecar (WF-2 shape).
    let (data, handle) = pending();
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 20, &ledger);
    assert!(!wf1_intent_dir(&data, COORDINATE).exists());
    wf1_assert_missing_evidence(&data, &handle);
}

fn wf1_assert_missing_evidence(data: &Temp, handle: &Arc<StoreHandle>) {
    let root = data.path().to_str().unwrap();
    let before = tree_bytes(data.path());
    let (tx, new_sha) = candle_wal::test_committed_receipt(root, COORDINATE);
    let permit = handle.try_new_write().unwrap();
    let error = writer::redo_new_coordinate(root, COORDINATE, &tx, &new_sha, &permit)
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::InvalidFormat, "{error}");
    assert!(error.detail.starts_with("coordinate absent from metadata"));
    drop(permit);
    candle_wal::recover_all(root).unwrap();
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(wf2_startup(handle).readiness()["ready"], true);
    assert_eq!(wf2_startup(handle).readiness()["pending_count"], 1);
    assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
    let error = commit(data, handle, COORDINATE, &rows(data, COORDINATE, DAY)).unwrap_err();
    assert!(
        format!("{error:#}").contains("new PREPARE refused"),
        "{error:#}"
    );
    assert_eq!(tree_bytes(data.path()), before);
}

#[test]
fn wf1_missing_candidate_keeps_absent_coordinate_diagnostic() {
    for name in ["intent", "payload", "page", "root", "active", "reservation"] {
        let (data, handle) = empty_store();
        wf1_failed_publication(
            &data,
            &handle,
            COORDINATE,
            "write",
            &paths::payload_ref(&epoch(), COORDINATE),
        );
        let path = if name == "reservation" {
            data.path()
                .join(paths::NAMESPACE)
                .join(format!("epochs/{}/publication-generations/2.json", epoch()))
        } else {
            wf1_intent_dir(&data, COORDINATE).join(format!("{name}.json"))
        };
        fs::remove_file(path).unwrap();
        wf1_assert_missing_evidence(&data, &handle);
    }
}

#[test]
fn wf1_evidence_read_distinguishes_not_found_from_io_failure() {
    let (data, handle) = empty_store();
    wf1_failed_publication(
        &data,
        &handle,
        COORDINATE,
        "write",
        &paths::payload_ref(&epoch(), COORDINATE),
    );
    let path = wf1_intent_dir(&data, COORDINATE).join("intent.json");
    let path = path
        .strip_prefix(data.path().join(paths::NAMESPACE))
        .unwrap();
    let root = data.path().to_str().unwrap();
    let (tx, new_sha) = candle_wal::test_committed_receipt(root, COORDINATE);
    let before = tree_bytes(data.path());
    for (errno, kind) in [
        (libc::ENOENT, ErrorKind::InvalidFormat),
        (libc::EIO, ErrorKind::StorageUnavailable),
        (libc::EACCES, ErrorKind::StorageUnavailable),
    ] {
        let permit = handle.try_new_write().unwrap();
        paths::READ_FAULT.with(|f| *f.borrow_mut() = Some((path.to_str().unwrap().into(), errno)));
        let result = writer::redo_new_coordinate(root, COORDINATE, &tx, &new_sha, &permit);
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        let error = result.err().unwrap();
        assert_eq!(error.kind, kind, "errno={errno}: {error}");
        assert_eq!(tree_bytes(data.path()), before);
    }
}

#[test]
fn wf1_candidate_binding_and_wal_authority_fail_closed() {
    if restart_case_in_child("wf1_candidate_binding_and_wal_authority_fail_closed") {
        return;
    }
    for mode in [
        "payload_missing",
        "page_missing",
        "root_missing",
        "active_missing",
        "intent_missing",
        "payload_whitespace",
        "payload_corrupt",
        "page_corrupt",
        "root_corrupt",
        "active_corrupt",
        "intent_corrupt",
        "tx",
        "coordinate",
        "epoch",
        "base",
        "sha",
        "target",
        "receipt",
        "delta",
        "reservation",
        "prepare_only",
        "abort",
        "canonical",
        "proof",
    ] {
        let (data, handle) = empty_store();
        wf1_failed_publication(
            &data,
            &handle,
            COORDINATE,
            "write",
            &paths::payload_ref(&epoch(), COORDINATE),
        );
        let dir = wf1_intent_dir(&data, COORDINATE);
        if mode == "payload_whitespace" {
            let path = dir.join("payload.json");
            let mut bytes = fs::read(&path).unwrap();
            bytes.push(b' ');
            write(path, &bytes);
        } else if let Some(name) = mode.strip_suffix("_missing") {
            fs::remove_file(dir.join(format!("{name}.json"))).unwrap();
        } else if let Some(name) = mode.strip_suffix("_corrupt") {
            write(dir.join(format!("{name}.json")), b"{}");
        } else if matches!(mode, "prepare_only" | "abort" | "proof") {
            let path = wal(&data, COORDINATE);
            let mut frames = records(&path);
            if mode == "prepare_only" {
                frames.pop();
            } else if mode == "abort" {
                frames[1]["kind"] = "ABORT".into();
            } else {
                frames[0]["proof_ids"] = serde_json::json!(["foreign"]);
            }
            write_records(&path, &frames);
        } else if mode == "canonical" {
            write(data.path().join(COORDINATE), b"invalid");
        } else {
            let path = dir.join("intent.json");
            let mut intent: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            match mode {
                "tx" => intent["tx_id"] = "another-tx".into(),
                "coordinate" => intent["coordinate"] = "candle-store/us/D/OTHER.csv".into(),
                "epoch" => intent["ledger_epoch"] = "b".repeat(64).into(),
                "base" => intent["base_root_sha256"] = "b".repeat(64).into(),
                "sha" => intent["new_sha"] = "b".repeat(64).into(),
                "target" => intent["payload"]["target"] = "../../escape".into(),
                "receipt" | "delta" => {
                    let name = if mode == "receipt" { "payload" } else { "page" };
                    let candidate = dir.join(format!("{name}.json"));
                    let mut value: Value =
                        serde_json::from_slice(&fs::read(&candidate).unwrap()).unwrap();
                    if mode == "receipt" {
                        value["projection_receipt"]["tx_id"] = "foreign".into();
                    } else {
                        value["entries"][0]["symbol"] = "FOREIGN".into();
                    }
                    let bytes = serde_json::to_vec(&value).unwrap();
                    write(candidate, &bytes);
                    intent[name]["sha256"] = sha(&bytes).into();
                }
                "reservation" => write(
                    data.path()
                        .join(paths::NAMESPACE)
                        .join(format!("epochs/{}/publication-generations/2.json", epoch())),
                    b"{}",
                ),
                _ => unreachable!(),
            }
            write(path, &serde_json::to_vec(&intent).unwrap());
        }
        drop(handle);
        let handle = owner(&data);
        let before = tree_bytes(data.path());
        candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
        assert_eq!(before, tree_bytes(data.path()), "{mode}");
        assert_eq!(wf2_startup(&handle).readiness()["ready"], true, "{mode}");
        assert_eq!(
            wf2_startup(&handle).readiness()["pending_count"],
            1,
            "{mode}"
        );
        assert!(
            !candle_wal::is_committed(data.path().to_str().unwrap(), COORDINATE).unwrap(),
            "{mode}"
        );
        assert!(
            commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).is_err(),
            "{mode}"
        );
        assert_eq!(
            records(&wal(&data, COORDINATE))
                .iter()
                .filter(|r| r["kind"] == "PREPARE")
                .count(),
            1
        );
    }
}

#[test]
fn wf1_pending_a_allows_existing_and_new_b_same_and_different_bucket() {
    for same in [true, false] {
        for existing in [true, false] {
            let (data, handle) = empty_store();
            let b = wf1_other(COORDINATE, same);
            if existing {
                commit(&data, &handle, &b, &rows(&data, &b, DAY)).unwrap();
            }
            wf1_failed_publication(&data, &handle, COORDINATE, "rename", "ACTIVE.json");
            let dir = wf1_intent_dir(&data, COORDINATE);
            let candidate = tree_bytes(&dir);
            let a_root: Value =
                serde_json::from_slice(&fs::read(dir.join("intent.json")).unwrap()).unwrap();
            let a_root_path = data
                .path()
                .join(paths::NAMESPACE)
                .join(a_root["root"]["target"].as_str().unwrap());
            let a_root_bytes = fs::read(&a_root_path).unwrap();
            // This must actually succeed despite A's unpublished g+1 root.
            commit(&data, &handle, &b, &rows(&data, &b, DAY + 86400)).unwrap();
            assert_applied(&data, &handle, &b);
            let b_payload = fs::read(payload(&data, &b)).unwrap();
            drop(handle);
            let handle = owner(&data);
            candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
            assert_eq!(fs::read(&a_root_path).unwrap(), a_root_bytes);
            assert_eq!(tree_bytes(&dir), candidate);
            assert_eq!(fs::read(payload(&data, &b)).unwrap(), b_payload);
            assert_applied(&data, &handle, &b);
            if existing {
                assert_applied(&data, &handle, COORDINATE);
                assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
            } else {
                assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 1);
                assert!(handle
                    .try_read_view()
                    .unwrap()
                    .metadata_entry(COORDINATE)
                    .unwrap()
                    .is_none());
                assert!(commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).is_err());
            }
            assert_eq!(wf2_startup(&handle).readiness()["ready"], true);
        }
    }
}

#[test]
fn wf1_multiple_new_candidates_first_valid_publication_only_and_fresh_view() {
    for same in [false, true] {
        let (data, handle) = empty_store();
        let b = wf1_other(COORDINATE, same);
        let invalid = "candle-store/us/D/BADINTENT.csv";
        for c in [COORDINATE, b.as_str(), invalid] {
            wf1_failed_publication(&data, &handle, c, "write", &paths::payload_ref(&epoch(), c));
        }
        write(wf1_intent_dir(&data, invalid).join("payload.json"), b"{}");
        let pinned = handle.try_read_view().unwrap();
        let preserved =
            [COORDINATE, b.as_str(), invalid].map(|c| tree_bytes(&wf1_intent_dir(&data, c)));
        candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
        let view = handle.try_read_view().unwrap();
        let published: Vec<_> = [COORDINATE, b.as_str()]
            .into_iter()
            .filter(|c| view.metadata_entry(c).unwrap().is_some())
            .collect();
        assert_eq!(published.len(), 1);
        assert!(view.metadata_entry(invalid).unwrap().is_none());
        assert!(pinned.metadata_entry(published[0]).unwrap().is_none());
        assert_applied(&data, &handle, published[0]);
        assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 2);
        let before = tree_bytes(data.path());
        candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
        assert_eq!(tree_bytes(data.path()), before);
        assert_eq!(
            [COORDINATE, b.as_str(), invalid].map(|c| tree_bytes(&wf1_intent_dir(&data, c))),
            preserved
        );
    }
}

#[test]
fn wf1_initial_global_identity_scan_and_redo_memory_budget() {
    let (data, handle) = empty_store();
    let c = "candle-store/krx/D/005930.csv";
    let alias = "candle-store/bonds/equity_kr/krx/D/005930.csv";
    assert_eq!(resolver()(c), resolver()(alias));
    assert_ne!(&sha(c.as_bytes())[..2], &sha(alias.as_bytes())[..2]);
    paths::READ_TRACE.with(|r| r.borrow_mut().clear());
    commit(&data, &handle, c, &rows(&data, c, DAY)).unwrap();
    let pages = paths::READ_TRACE.with(|r| {
        r.borrow()
            .iter()
            .filter(|p| p.contains("metadata/pages/"))
            .cloned()
            .collect::<BTreeSet<_>>()
    });
    assert_eq!(pages.len(), 256);
    println!(
        "WF1 initial global validation: distinct_pages={}",
        pages.len()
    );
    let input = rows(&data, alias, DAY);
    let before = tree_bytes(data.path());
    assert!(commit(&data, &handle, alias, &input).is_err());
    assert_eq!(tree_bytes(data.path()), before);
    assert!(!wal(&data, alias).exists());

    let (data, handle) = empty_store();
    wf1_failed_publication(
        &data,
        &handle,
        COORDINATE,
        "write",
        &paths::payload_ref(&epoch(), COORDINATE),
    );
    let permit = handle.try_new_write().unwrap();
    let (tx, new_sha) =
        candle_wal::test_committed_receipt(data.path().to_str().unwrap(), COORDINATE);
    let remaining = handle.caps.max_hot_transient_bytes - handle.memory_usage().1;
    let ticket = handle.transient.reserve(remaining).unwrap();
    let before = tree_bytes(data.path());
    let error = writer::redo_new_coordinate(
        data.path().to_str().unwrap(),
        COORDINATE,
        &tx,
        &new_sha,
        &permit,
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::CapacityExceeded);
    assert_eq!(before, tree_bytes(data.path()));
    drop(ticket);
    candle_wal::TEST_REDO_RESERVED_BYTES.with(|v| v.set(0));
    commit(
        &data,
        &handle,
        COORDINATE,
        &rows(&data, COORDINATE, DAY + 86400),
    )
    .unwrap();
    assert!(candle_wal::TEST_REDO_RESERVED_BYTES.with(|v| v.get()) > 0);
    assert_eq!(handle.memory_usage().1, 0);
    assert_applied(&data, &handle, COORDINATE);
}

fn wf1_bucket(c: &str) -> usize {
    usize::from_str_radix(&sha(c.as_bytes())[..2], 16).unwrap()
}
fn wf1_distinct(avoid: &[&str]) -> String {
    (0..100_000)
        .map(|i| format!("candle-store/us/D/WF{i:06}.csv"))
        .find(|v| avoid.iter().all(|a| wf1_bucket(a) != wf1_bucket(v)))
        .unwrap()
}
fn wf1_trace_pages() -> BTreeSet<String> {
    paths::READ_TRACE.with(|r| {
        r.borrow()
            .iter()
            .filter(|p| p.contains("metadata/pages/"))
            .cloned()
            .collect()
    })
}
fn wf1_root_page_path(data: &Temp, index: usize) -> String {
    let ns = data.path().join(paths::NAMESPACE);
    let active: Value = serde_json::from_slice(&fs::read(ns.join("ACTIVE.json")).unwrap()).unwrap();
    let root: Value = serde_json::from_slice(
        &fs::read(ns.join(active["metadata_root_ref"].as_str().unwrap())).unwrap(),
    )
    .unwrap();
    root["pages"][index]["path"].as_str().unwrap().to_owned()
}
fn wf1_store_with(caps: &Caps) -> (Temp, Arc<StoreHandle>) {
    let data = Temp::new();
    let handle = StoreHandle::open_owner(data.path(), caps, resolver()).unwrap();
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 1, &ledger);
    (data, handle)
}

#[test]
fn wf1_warm_new_coordinates_validate_incrementally_and_preserve_global_invariants() {
    let (data, handle) = empty_store();
    let c1 = "candle-store/krx/D/005930.csv";
    let alias = "candle-store/bonds/equity_kr/krx/D/005930.csv";
    let c2 = wf1_distinct(&[c1, alias]);
    let c3 = wf1_distinct(&[c1, alias, &c2]);
    paths::READ_TRACE.with(|r| r.borrow_mut().clear());
    commit(&data, &handle, c1, &rows(&data, c1, DAY)).unwrap();
    assert_eq!(wf1_trace_pages().len(), 256);
    for c in [&c2, &c3] {
        paths::READ_TRACE.with(|r| r.borrow_mut().clear());
        commit(&data, &handle, c, &rows(&data, c, DAY)).unwrap();
        let pages = wf1_trace_pages();
        assert!(pages.len() <= 3, "warm commit re-read {} pages", pages.len());
        assert_applied(&data, &handle, c);
    }
    // Cross-bucket Identity alias is still rejected from the warm index.
    let input = rows(&data, alias, DAY);
    let before = tree_bytes(data.path());
    let error = commit(&data, &handle, alias, &input).unwrap_err();
    assert!(format!("{error:?}").contains("collides"), "{error:?}");
    assert_eq!(tree_bytes(data.path()), before);
    assert!(!wal(&data, alias).exists());

    // max_series is enforced from the warm index as well.
    let caps = Caps {
        max_series: 2,
        ..Caps::default()
    };
    let (data, handle) = wf1_store_with(&caps);
    let a = wf1_distinct(&[]);
    let b = wf1_distinct(&[&a]);
    let c = wf1_distinct(&[&a, &b]);
    commit(&data, &handle, &a, &rows(&data, &a, DAY)).unwrap();
    commit(&data, &handle, &b, &rows(&data, &b, DAY)).unwrap();
    let input = rows(&data, &c, DAY);
    let before = tree_bytes(data.path());
    let error = commit(&data, &handle, &c, &input).unwrap_err();
    assert!(format!("{error:?}").contains("series cap"), "{error:?}");
    assert_eq!(tree_bytes(data.path()), before);
    assert!(!wal(&data, &c).exists());
}

#[test]
fn wf1_warm_cache_fails_closed_on_unchanged_bucket_delete_tamper_fault_and_invalidation() {
    for case in ["delete", "tamper", "fault"] {
        let (data, handle) = empty_store();
        let c1 = wf1_distinct(&[]);
        let c2 = wf1_distinct(&[&c1]);
        let c3 = wf1_distinct(&[&c1, &c2]);
        commit(&data, &handle, &c1, &rows(&data, &c1, DAY)).unwrap();
        commit(&data, &handle, &c2, &rows(&data, &c2, DAY)).unwrap();
        let victim = (0..256)
            .find(|i| ![&c1, &c2, &c3].iter().any(|c| wf1_bucket(c) == *i))
            .unwrap();
        let rel = wf1_root_page_path(&data, victim);
        let file = data.path().join(paths::NAMESPACE).join(&rel);
        let input = rows(&data, &c3, DAY);
        match case {
            "delete" => fs::remove_file(&file).unwrap(),
            "tamper" => fs::write(&file, b"{\"tampered\":true}").unwrap(),
            _ => paths::READ_FAULT.with(|f| *f.borrow_mut() = Some((rel.clone(), libc::EIO))),
        }
        let before = tree_bytes(data.path());
        let result = commit(&data, &handle, &c3, &input);
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        assert!(result.is_err(), "{case} must fail closed");
        assert_eq!(tree_bytes(data.path()), before, "{case}");
        assert!(!wal(&data, &c3).exists(), "{case}");
        assert!(handle.metadata_index.lock().unwrap().is_none(), "{case}");
    }

    // clear_readiness drops the index: next new coordinate is a full cold scan.
    let (data, handle) = empty_store();
    let c1 = wf1_distinct(&[]);
    let c2 = wf1_distinct(&[&c1]);
    let c3 = wf1_distinct(&[&c1, &c2]);
    commit(&data, &handle, &c1, &rows(&data, &c1, DAY)).unwrap();
    commit(&data, &handle, &c2, &rows(&data, &c2, DAY)).unwrap();
    assert!(handle.metadata_index.lock().unwrap().is_some());
    handle.clear_readiness();
    paths::READ_TRACE.with(|r| r.borrow_mut().clear());
    commit(&data, &handle, &c3, &rows(&data, &c3, DAY)).unwrap();
    assert_eq!(wf1_trace_pages().len(), 256);

    // The index is retained only within the metadata cache budget; a cap
    // below its estimate means "do not retain" (uncached scan next commit).
    let estimated = handle
        .metadata_index
        .lock()
        .unwrap()
        .as_ref()
        .map(|i| i.estimated_bytes())
        .unwrap();
    let index = handle.metadata_index.lock().unwrap();
    let index = index.as_ref().unwrap();
    assert!(estimated > 0);
    assert!(index.retainable(handle.caps.max_metadata_lock_pin_cache_bytes));
    assert!(!index.retainable(estimated - 1));
    // Empty 256-bucket skeleton + 100k coordinates (Identity + 160 B overhead +
    // 128 B of strings each) must still fit the default cache budget (stay warm).
    assert!(
        estimated + 100_000 * (std::mem::size_of::<Identity>() + 160 + 128)
            <= Caps::default().max_metadata_lock_pin_cache_bytes
    );
}

#[test]
fn wf1_published_candidate_settled_and_applied_interruptions_use_existing_recovery() {
    for settled_exists in [false, true] {
        let (data, handle) = empty_store();
        wf1_failed_publication(
            &data,
            &handle,
            COORDINATE,
            "write",
            &paths::payload_ref(&epoch(), COORDINATE),
        );
        let root = data.path().to_str().unwrap();
        let (tx, new_sha) = candle_wal::test_committed_receipt(root, COORDINATE);
        let permit = handle.try_new_write().unwrap();
        writer::redo_new_coordinate(root, COORDINATE, &tx, &new_sha, &permit).unwrap();
        assert_eq!(
            records(&wal(&data, COORDINATE)).last().unwrap()["kind"],
            "COMMIT"
        );
        let settled = data
            .path()
            .join(format!("candle-ingestion/wal/{tx}.settled.json"));
        if settled_exists {
            crate::candle_provenance::immutable(
                &settled,
                &serde_json::to_string(
                    &serde_json::json!({"tx_id":tx,"coordinate":COORDINATE,"rows_written":1}),
                )
                .unwrap(),
            )
            .unwrap();
        } else {
            // A visible candidate whose settled publication fails must stay pending.
            fs::create_dir(&settled).unwrap();
            candle_wal::recover_all(root).unwrap();
            assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 1);
            assert!(!candle_wal::is_committed(root, COORDINATE).unwrap());
            fs::remove_dir(&settled).unwrap();
        }
        // Existing coordinates must not depend on their original sidecar.
        fs::remove_dir_all(wf1_intent_dir(&data, COORDINATE)).unwrap();
        let other = wf1_other(COORDINATE, true);
        commit(&data, &handle, &other, &rows(&data, &other, DAY)).unwrap();
        drop((permit, handle));
        let handle = owner(&data);
        candle_wal::recover_all(root).unwrap();
        assert_applied(&data, &handle, COORDINATE);
        assert_applied(&data, &handle, &other);
        assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 0);
    }
}

#[test]
fn wf1_epoch_change_refuses_old_intent_and_initial_cap_still_applies() {
    let (data, handle) = empty_store();
    wf1_failed_publication(
        &data,
        &handle,
        COORDINATE,
        "write",
        &paths::payload_ref(&epoch(), COORDINATE),
    );
    let old_dir = wf1_intent_dir(&data, COORDINATE);
    let old_intent = tree_bytes(&old_dir);
    let old_permit = handle.try_new_write().unwrap();
    let ns = data.path().join(paths::NAMESPACE);
    let view = handle.try_read_view().unwrap();
    let mut active = view.active().unwrap().clone();
    let mut root = view.root().unwrap().clone();
    let new_epoch = "b".repeat(64);
    root.ledger_epoch = new_epoch.clone();
    for page_ref in &mut root.pages {
        let mut page = decode_page(&fs::read(ns.join(&page_ref.path)).unwrap(), &handle.caps)
            .unwrap()
            .0;
        page.ledger_epoch = new_epoch.clone();
        let bytes = encode(&page).unwrap();
        page_ref.sha256 = sha(&bytes);
        page_ref.path = paths::page_ref(&new_epoch, &page_ref.bucket, &page_ref.sha256);
        write(ns.join(&page_ref.path), &bytes);
    }
    active.ledger_epoch = new_epoch.clone();
    active.metadata_root_ref = paths::root_ref(&new_epoch, root.metadata_generation);
    let bytes = encode(&root).unwrap();
    active.metadata_root_sha256 = sha(&bytes);
    write(ns.join(&active.metadata_root_ref), &bytes);
    write(ns.join("ACTIVE.json"), &encode(&active).unwrap());
    // Even copying a complete old intent into the new lookup location cannot
    // authorize it in a new epoch.
    let new_dir = PathBuf::from(old_dir.to_str().unwrap().replace(&epoch(), &new_epoch));
    for (path, bytes) in &old_intent {
        write(new_dir.join(path), bytes);
    }
    assert_eq!(
        old_permit
            .check_coordinate(data.path(), COORDINATE)
            .unwrap_err()
            .kind,
        ErrorKind::UnknownActivation
    );
    drop((view, old_permit, handle));
    let handle = owner(&data);
    let before = tree_bytes(data.path());
    candle_wal::recover_all(data.path().to_str().unwrap()).unwrap();
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(tree_bytes(&old_dir), old_intent);
    assert_eq!(wf2_startup(&handle).readiness()["pending_count"], 1);
    assert!(handle
        .try_read_view()
        .unwrap()
        .metadata_entry(COORDINATE)
        .unwrap()
        .is_none());

    let data = Temp::new();
    let caps = Caps {
        max_series: 1,
        ..Caps::default()
    };
    let handle = StoreHandle::open_owner(data.path(), &caps, resolver()).unwrap();
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 1, &ledger);
    commit(&data, &handle, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    let other = wf1_other(COORDINATE, false);
    let input = rows(&data, &other, DAY);
    let before = tree_bytes(data.path());
    let error = commit(&data, &handle, &other, &input).unwrap_err();
    assert_eq!(
        error.downcast_ref::<StoreError>().unwrap().kind,
        ErrorKind::CapacityExceeded
    );
    assert_eq!(tree_bytes(data.path()), before);
    assert!(!wal(&data, &other).exists());
}

#[test]
fn cal0a_wal_legacy_weekend_replay_then_new_composite_proof() {
    use crate::data_integrity_ledger as calendar;
    let (data, handle) = empty_store();
    mixed_weekend_calendar(&data);
    let c = "candle-store/us/1m/CAL0A.csv";
    // Sunday 20:30 ET belongs to Monday's daytime session, while WAL physical
    // dates stay ET calendar dates. Neither closed regular proof drops this row.
    let input = rows(&data, c, utc("2026-09-07T00:30:00Z"));
    commit(&data, &handle, c, &input).unwrap();
    {
        let view = handle.try_read_view().unwrap();
        assert_eq!(
            view.coordinate(c).unwrap().envelope.logical.dates[0].calendar_proof_id,
            ""
        );
    }
    // A pre-upgrade COMMIT without APPLIED must redo after the calendar gains
    // its weekend rule too; retain the old logical unavailable marker as input.
    stage_pending(&data, c, &input);
    drop(handle);
    let rule =
        calendar::weekend_rules::make("us", "regular", "20260906", "20120103", "20261231").unwrap();
    let provider = calendar::cal0_weekend_tests::us_provider(data.path(), "20260906", false);
    let resolved =
        calendar::calendar_resolver::resolve_calendar_evidence(vec![rule.clone(), provider]);
    assert_ne!(resolved.proof.proof_id, rule.proof.proof_id);
    calendar::write_market_ledger(
        data.path(),
        &calendar::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: calendar::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "cal0a".into(),
            entries: vec![resolved.clone()],
        },
        crate::calendar_contract::MAX_MARKET_BYTES,
        crate::calendar_contract::MAX_MARKET_ENTRIES,
    )
    .unwrap();
    let mut restarted = Startup::acquire(data.path().to_str().unwrap());
    restarted.error = candle_wal::recover_all(data.path().to_str().unwrap())
        .err()
        .map(|e| e.to_string());
    assert_eq!(
        restarted.readiness()["ready"],
        true,
        "{:?}",
        restarted.error
    );
    let handle = restarted.owner.as_ref().unwrap();
    assert_applied(&data, handle, c);
    commit(&data, handle, c, &input).unwrap();
    assert_applied(&data, handle, c);
    let view = handle.try_read_view().unwrap();
    let day = &view.coordinate(c).unwrap().envelope.logical.dates[0];
    assert_eq!(day.trading_date, "20260906");
    assert_eq!(day.observed_rows, input.len());
    assert_eq!(day.calendar_proof_id, "");
}

#[path = "boot_fast_tests.rs"]
mod boot_fast_tests;

#[path = "boot_fast_startup_tests.rs"]
mod boot_fast_startup_tests;

#[path = "../candle_audit/tests.rs"]
mod audit_tests;

#[path = "../candle_audit/release_tests.rs"]
mod audit_release_tests;

#[test]
fn uncover_optional_proof_absence_and_marker_preserve_applied_values() {
    let (data, handle) = empty_store();
    let root = data.path().to_str().unwrap();
    let input = rows(&data, COORDINATE, DAY);
    commit(&data, &handle, COORDINATE, &input).unwrap();
    fs::remove_file(crate::candle_provenance::path(root, &input[0].proof_id)).unwrap();
    write(data.path().join(format!("{COORDINATE}.recovery-conflict")), b"diagnostic-only");
    candle_wal::recover_startup(root).unwrap();
    assert_eq!(handle.recovery_status()["pending_count"], 0);
    assert_eq!(crate::candle_csv::read(&data.path().join(COORDINATE)).unwrap(), input);
    let next = rows(&data, COORDINATE, DAY + 86400);
    let permit = crate::series_ledger_store::RuntimeWritePermit::New(handle.try_new_write().unwrap());
    candle_wal::merge_runtime(&permit, root, &data.path().join(COORDINATE), next.clone(), "D", candle_wal::MergeMode::Upsert).unwrap();
    let expected = [input, next].concat();
    let path = data.path().join(COORDINATE);
    assert_eq!(crate::candle_csv::read(&path).unwrap(), expected);
    fs::remove_file(wal(&data, COORDINATE)).unwrap();
    assert!(candle_wal::readable(&path));
    assert_eq!(crate::candle_csv::read(&path).unwrap(), expected, "WAL absence alone preserves values");
    let mut damaged = expected;
    damaged[0].candle.close += 0.125;
    damaged[0].seal();
    fs::write(&path, damaged.iter().map(Row::encode).collect::<String>()).unwrap();
    let before = tree_bytes(data.path());
    assert!(!candle_wal::readable(&path));
    assert!(crate::candle_csv::read(&path).is_err());
    assert!(candle_wal::commit_new(match &permit { crate::series_ledger_store::RuntimeWritePermit::New(p) => p, _ => unreachable!() },
        root, &path, &damaged).is_err());
    assert_eq!(tree_bytes(data.path()), before, "actual receipt/CSV contradiction cannot be overwritten");
}

struct HotSlotBarrier {
    parties: usize,
    count: std::sync::Mutex<usize>,
    cv: std::sync::Condvar,
}
impl HotSlotBarrier {
    fn new(parties: usize) -> Self {
        Self {
            parties,
            count: std::sync::Mutex::new(0),
            cv: std::sync::Condvar::new(),
        }
    }
    fn wait(&self, timeout: std::time::Duration) -> bool {
        let mut count = self.count.lock().unwrap();
        *count += 1;
        if *count >= self.parties {
            self.cv.notify_all();
            return true;
        }
        let deadline = std::time::Instant::now() + timeout;
        while *count < self.parties {
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return false;
            };
            let (guard, result) = self.cv.wait_timeout(count, remaining).unwrap();
            count = guard;
            if result.timed_out() && *count < self.parties {
                return false;
            }
        }
        true
    }
}

#[test]
fn inc_wal_four_krx_workers_hold_hot_slots_concurrently_and_commit() {
    let (data, handle) = empty_store();
    let coordinates = [
        "candle-store/krx/D/005305.csv",
        "candle-store/krx/D/005300.csv",
        "candle-store/krx/D/005320.csv",
        "candle-store/krx/D/005360.csv",
    ];
    assert_eq!(handle.caps.hot_projection_concurrency, 4);
    for coordinate in coordinates {
        commit(&data, &handle, coordinate, &rows(&data, coordinate, DAY)).unwrap();
    }
    let root = data.path().to_str().unwrap().to_owned();
    let barrier = Arc::new(HotSlotBarrier::new(coordinates.len()));
    let peak = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let errors = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let workers: Vec<_> = coordinates
        .iter()
        .map(|coordinate| {
            let coordinate = (*coordinate).to_owned();
            let input = rows(&data, &coordinate, DAY + 86_400);
            let handle = handle.clone();
            let root = root.clone();
            let barrier = barrier.clone();
            let peak = peak.clone();
            let errors = errors.clone();
            std::thread::spawn(move || {
                let path = Path::new(&root).join(&coordinate);
                let permit = match handle.try_new_write() {
                    Ok(permit) => permit,
                    Err(error) => {
                        errors
                            .lock()
                            .unwrap()
                            .push(format!("{coordinate}: permit {error:?}"));
                        return;
                    }
                };
                let barrier_for_hook = barrier.clone();
                let peak_for_hook = peak.clone();
                writer::TEST_HOT_SLOT_HOOK.with(|hook| {
                    *hook.borrow_mut() = Some(Box::new(move |store: &StoreHandle| {
                        if !barrier_for_hook.wait(std::time::Duration::from_secs(3)) {
                            return Err(StoreError::new(
                                ErrorKind::InvalidFormat,
                                "hot-slot barrier timed out",
                            ));
                        }
                        peak_for_hook.fetch_max(
                            store.hot_projection_in_use(),
                            std::sync::atomic::Ordering::SeqCst,
                        );
                        Ok(())
                    }));
                });
                let lock = crate::backfill_util::file_lock(&path);
                let _csv = lock.try_lock().unwrap();
                if let Err(error) = candle_wal::merge_runtime(
                    &RuntimeWritePermit::New(permit),
                    &root,
                    &path,
                    input.as_slice(),
                    "D",
                    candle_wal::MergeMode::Upsert,
                ) {
                    errors
                        .lock()
                        .unwrap()
                        .push(format!("{coordinate}: {error:#}"));
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let failures = errors.lock().unwrap().clone();
    assert!(
        failures.is_empty(),
        "concurrent hot projection failures: {failures:?}"
    );
    let peak_slots = peak.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        peak_slots >= coordinates.len(),
        "all four workers must hold hot slots concurrently, peak={peak_slots}"
    );
    for coordinate in coordinates {
        let path = data.path().join(coordinate);
        assert_eq!(
            crate::candle_csv::read(&path).unwrap().len(),
            2,
            "{coordinate}"
        );
        let (tx, new_sha) = candle_wal::test_committed_receipt(&root, coordinate);
        assert_eq!(
            crate::candle_csv::sha(&fs::read(&path).unwrap()),
            new_sha,
            "{coordinate} CSV/WAL hash"
        );
        assert_applied(&data, &handle, coordinate);
        let view = handle.try_read_view().unwrap();
        let receipt = view
            .coordinate(coordinate)
            .unwrap()
            .envelope
            .projection_receipt
            .unwrap();
        assert_eq!(receipt.tx_id, tx, "{coordinate}");
        assert_eq!(receipt.new_sha, new_sha, "{coordinate}");
    }
    assert_eq!(handle.memory_usage().1, 0);
}
