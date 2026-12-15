//! Approved A-1/A-2/A-3 only. Reuse the physical-v2/WAL fixtures directly.
use super::*;
use crate::candle_audit::{self as audit, Clock, Outcome};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[derive(Default)]
struct FakeClock {
    wall: Cell<u64>,
    cpu: Cell<u64>,
}
impl Clock for FakeClock {
    fn wall(&self) -> u64 {
        self.wall.get()
    }
    fn cpu(&self) -> u64 {
        self.cpu.get()
    }
    fn sleep(&self, d: Duration) {
        self.wall.set(self.wall.get() + d.as_nanos() as u64);
    }
}
fn run(_data: &Temp, h: &Arc<StoreHandle>) -> audit::Report {
    audit::inspect_test_clock(
        h,
        COORDINATE,
        Arc::new(AtomicBool::new(false)),
        Rc::new(FakeClock::default()),
    )
}
// Real fence-age assertions need the production SystemClock; a FakeClock only
// moves when a sleep goes through it, so it cannot age a real deschedule.
fn run_system(_data: &Temp, h: &Arc<StoreHandle>) -> audit::Report {
    audit::inspect(h, COORDINATE, Arc::new(AtomicBool::new(false)))
}
// Only stable fixtures use this API retry contract. Intentional Busy/Changed
// race assertions below still inspect one attempt. A retry cannot hide mutation.
fn stable_fixture_report(
    data: &Temp, h: &Arc<StoreHandle>, mut inspect: impl FnMut() -> audit::Report,
) -> audit::Report {
    let before = tree_bytes(data.path());
    let pending = h.recovery_status();
    for attempt in 1..=5 {
        let report = inspect();
        if attempt < 5 && matches!(report.outcome, Outcome::Busy | Outcome::Changed) {
            assert!(tree_bytes(data.path()) == before, "cannot retry changed fixture bytes");
            assert_eq!(h.recovery_status(), pending, "cannot retry changed recovery state");
            eprintln!("stable fixture retry={attempt}: {report:?}");
            std::thread::yield_now();
            continue;
        }
        return report;
    }
    unreachable!()
}

#[test]
fn boot_audit_transient_causes_are_global_admission_and_real_fence_age() {
    let (data, h) = empty_store();
    let c = COORDINATE;
    let input = rows(&data, c, DAY);
    commit(&data, &h, c, &input).unwrap();
    let before = tree_bytes(data.path());
    let pending = h.recovery_status();
    let busy = crate::candle_store::collection_gate::test_with_audit_map_locked(|| run(&data, &h));
    assert_eq!(busy.outcome, Outcome::Busy, "{busy:?}");
    assert!(busy.detail.as_deref().unwrap().contains("audit maintenance/retirement busy"), "{busy:?}");
    assert_eq!(busy.counters.fences, 0);
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(h.recovery_status(), pending);
    eprintln!("A5 global admission: {busy:?}");
    for attempt in 1..=5 {
        audit::HOOK.with(|hook| *hook.borrow_mut() = Some(Box::new(|stage| {
            if stage == 5 { std::thread::sleep(Duration::from_millis(35)); }
        })));
        let expired = run_system(&data, &h);
        audit::HOOK.with(|hook| hook.borrow_mut().take());
        assert_eq!(tree_bytes(data.path()), before);
        assert_eq!(h.recovery_status(), pending);
        if expired.outcome == Outcome::Busy && attempt < 5 {
            std::thread::yield_now();
            continue;
        }
        assert_eq!(expired.outcome, Outcome::Changed, "{expired:?}");
        assert!(expired.counters.fence_overruns > 0, "{expired:?}");
        assert!(expired.counters.fence_max_ns > 25_000_000, "{expired:?}");
        eprintln!("A5 real fence expiry: {expired:?}");
        break;
    }
    let mut healthy_attempts = 0;
    let healthy = stable_fixture_report(&data, &h, || {
        healthy_attempts += 1;
        if healthy_attempts == 1 {
            crate::candle_store::collection_gate::test_with_audit_map_locked(|| record(&data, &h, c))
        } else { record(&data, &h, c) }
    });
    assert_eq!((healthy.outcome, healthy.recording), (Outcome::Verified, audit::Recording::NoFinding), "{healthy:?}");
    assert!(healthy_attempts >= 2 && healthy_attempts <= 5);
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
        crate::candle_provenance::path(data.path().to_str().unwrap(), &input[0].proof_id)).unwrap()).unwrap();
    let raw = data.path().join(&proof.provider_proofs[0].raw_response_ref);
    let raw_bytes = fs::read(&raw).unwrap();
    fs::remove_file(&raw).unwrap();
    let mut expired_once = false;
    let unavailable = stable_fixture_report(&data, &h, || {
        if !expired_once {
            audit::HOOK.with(|hook| *hook.borrow_mut() = Some(Box::new(|stage| {
                if stage == 5 { std::thread::sleep(Duration::from_millis(35)); }
            })));
        }
        let report = run_system(&data, &h);
        audit::HOOK.with(|hook| hook.borrow_mut().take());
        expired_once |= report.outcome == Outcome::Changed && report.counters.fence_overruns > 0;
        report
    });
    assert!(expired_once);
    assert_eq!(unavailable.outcome, Outcome::Unavailable, "{unavailable:?}");
    fs::write(raw, raw_bytes).unwrap();
    // A genuine input change cannot be normalized into a transient retry.
    let path = data.path().join(c);
    let bytes = fs::read(&path).unwrap();
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stable_fixture_report(&data, &h, || {
            fs::write(&path, b"changed actual CSV\n").unwrap();
            crate::candle_store::collection_gate::test_with_audit_map_locked(|| run(&data, &h))
        })
    }));
    assert!(refused.is_err(), "changed fixture must not be retried");
    fs::write(&path, bytes).unwrap();
}

#[test]
fn boot_audit_a1_content_and_normal_writer_fences() {
    let (data, h) = empty_store();
    let c = COORDINATE;
    let input = rows(&data, c, DAY);
    commit(&data, &h, c, &input).unwrap();
    let before = tree_bytes(data.path());
    let base = h.memory_usage();
    let report = run(&data, &h);
    assert_eq!(report.outcome, Outcome::Verified, "{report:?}");
    assert_eq!(report.coordinate, c);
    assert_eq!(report.counters.fences, 2);
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(h.memory_usage(), base);
    // B1: equal root bytes at an alias are not the epoch/generation root.
    {
        let namespace = data.path().join(paths::NAMESPACE);
        let active_path = namespace.join("ACTIVE.json");
        let original = fs::read(&active_path).unwrap();
        let mut active: Value = serde_json::from_slice(&original).unwrap();
        let root_bytes =
            fs::read(namespace.join(active["metadata_root_ref"].as_str().unwrap())).unwrap();
        let alias = namespace.join("alias-root.json");
        fs::write(&alias, root_bytes).unwrap();
        active["metadata_root_ref"] = "alias-root.json".into();
        fs::write(&active_path, serde_json::to_vec(&active).unwrap()).unwrap();
        assert_eq!(
            h.try_read_view().err().unwrap().kind,
            ErrorKind::InvalidPath
        );
        let before = tree_bytes(data.path());
        let pending = h.recovery_status();
        let report = run(&data, &h);
        assert_eq!(report.outcome, Outcome::GlobalTrust, "{report:?}");
        assert_eq!(report.counters.fences, 1);
        assert_eq!(report.counters.fence_reads, 0);
        assert_eq!(tree_bytes(data.path()), before);
        assert_eq!(h.recovery_status(), pending);
        assert_eq!(h.memory_usage(), base);
        fs::write(&active_path, original).unwrap();
        fs::remove_file(alias).unwrap();
    }
    // B2: serde's Io category retains EIO even when anyhow cannot downcast
    // the wrapped OS error directly. Real syntax/data errors remain evidence.
    let io: anyhow::Error =
        serde_json::Error::io(std::io::Error::from_raw_os_error(libc::EIO)).into();
    assert!(io.downcast_ref::<std::io::Error>().is_none());
    assert_eq!(audit::test_classify(&io), Outcome::Unavailable);
    for kind in [std::io::ErrorKind::Other, std::io::ErrorKind::WouldBlock,
                 std::io::ErrorKind::Interrupted, std::io::ErrorKind::TimedOut] {
        let error: anyhow::Error = std::io::Error::from(kind).into();
        assert_eq!(audit::test_classify_scope(&error), Outcome::Unavailable);
    }
    let missing: anyhow::Error = std::io::Error::from(std::io::ErrorKind::NotFound).into();
    assert_eq!(audit::test_classify_scope(&missing), Outcome::GlobalTrust);
    assert_eq!(audit::test_classify(&missing), Outcome::Unavailable);
    let syntax: anyhow::Error = serde_json::from_slice::<Value>(br#"{"x": ]}"#)
        .unwrap_err()
        .into();
    assert_eq!(audit::test_classify(&syntax), Outcome::Corruption);
    let data_error: anyhow::Error = serde_json::from_slice::<u64>(br#""not-a-number""#)
        .unwrap_err()
        .into();
    assert_eq!(audit::test_classify(&data_error), Outcome::Corruption);
    let root = data.path().to_str().unwrap();
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(
        &fs::read(crate::candle_provenance::path(root, &input[0].proof_id)).unwrap(),
    )
    .unwrap();
    let raw = data.path().join(&proof.provider_proofs[0].raw_response_ref);
    let raw_bytes = fs::read(&raw).unwrap();
    fs::write(&raw, b"damaged").unwrap();
    assert_eq!(run(&data, &h).outcome, Outcome::Corruption);
    fs::remove_file(&raw).unwrap();
    let unavailable = stable_fixture_report(&data, &h, || run(&data, &h));
    assert_eq!(unavailable.outcome, Outcome::Unavailable, "{unavailable:?}");
    let unrecorded = stable_fixture_report(&data, &h, || record(&data, &h, c));
    assert_eq!(unrecorded.outcome, Outcome::Unavailable, "{unrecorded:?}");
    assert_eq!(h.recovery_status()["pending_count"], 0);
    assert_eq!(crate::candle_csv::read(&data.path().join(c)).unwrap(), input);
    fs::write(&raw, &raw_bytes).unwrap();
    assert_eq!(h.recovery_status()["pending_count"], 0);
    // A real writer on another thread has no audit TLS/limiter/parse budget.
    for (same, at) in [(true, 0), (false, 0), (false, 2)] {
        let root = data.path().to_path_buf();
        let writer = h.clone();
        let mut fired = false;
        audit::HOOK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |stage| {
                if stage != at || fired {
                    return;
                }
                fired = true;
                let root = root.clone();
                let writer = writer.clone();
                std::thread::spawn(move || {
                    let c = if same {
                        COORDINATE
                    } else if at == 0 {
                        "candle-store/us/D/MSFT.csv"
                    } else {
                        "candle-store/us/D/GOOG.csv"
                    };
                    let input = attributed_gate_rows(
                        root.to_str().unwrap(),
                        c,
                        DAY + 86400,
                        "audit-writer",
                    );
                    let permit = writer.try_new_write().unwrap();
                    let path = root.join(c);
                    let lock = crate::backfill_util::file_lock(&path);
                    let _csv = lock.try_lock().unwrap();
                    candle_wal::commit_new(&permit, root.to_str().unwrap(), &path, &input).unwrap();
                })
                .join()
                .unwrap();
            }))
        });
        let report = run(&data, &h);
        if at == 2 {
            assert_eq!(report.counters.fences, 3);
            assert_eq!(
                report.counters.bytes[4],
                fs::metadata(data.path().join(c)).unwrap().len()
            );
        }
        audit::HOOK.with(|h| h.borrow_mut().take());
        assert_eq!(
            report.outcome,
            if same {
                Outcome::Changed
            } else {
                Outcome::Verified
            },
            "{report:?}"
        );
    }
    assert_eq!(h.memory_usage(), base);
    assert_eq!(h.recovery_status()["pending_count"], 0);
    let cancelled = Arc::new(AtomicBool::new(true));
    assert_eq!(audit::inspect(&h, c, cancelled).outcome, Outcome::Cancelled);
    let permit = h.try_new_write().unwrap();
    let path = data.path().join(c);
    let lock = crate::backfill_util::file_lock(&path);
    let guard = lock.try_lock().unwrap();
    assert_eq!(run(&data, &h).outcome, Outcome::Busy);
    drop(guard);
    drop(permit);
    // Scope corruption must not be downgraded into a local evidence verdict.
    let active = data.path().join(paths::NAMESPACE).join("ACTIVE.json");
    let saved = fs::read(&active).unwrap();
    fs::write(&active, b"{").unwrap();
    assert_eq!(run(&data, &h).outcome, Outcome::GlobalTrust);
    fs::write(&active, saved).unwrap();
    let budget = h.transient.reserve(h.transient.remaining()).unwrap();
    assert_eq!(run(&data, &h).outcome, Outcome::Busy);
    drop(budget);
    let p = payload(&data, c);
    let saved = fs::read(&p).unwrap();
    let mut envelope: Value = serde_json::from_slice(&saved).unwrap();
    envelope["projection_receipt"] = Value::Null;
    fs::write(&p, serde_json::to_vec(&envelope).unwrap()).unwrap();
    assert_eq!(run(&data, &h).outcome, Outcome::Nonterminal);
    fs::write(&p, saved).unwrap();
    stage_pending(&data, c, &rows(&data, c, DAY + 2 * 86400));
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 20, &ledger);
    let before = tree_bytes(data.path());
    assert_eq!(run(&data, &h).outcome, Outcome::Nonterminal);
    assert_eq!(h.recovery_status()["pending_count"], 0);
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(h.memory_usage(), base);
}

#[test]
fn boot_audit_a2_zero_tokens_cpu_debt_and_large_preparation() {
    let (data, h) = empty_store();
    commit(&data, &h, COORDINATE, &rows(&data, COORDINATE, DAY)).unwrap();
    // Legal 8 MiB JSON input with a small decoded object, exercising the file
    // cap without constructing a different logical projection or weak receipt.
    let p = payload(&data, COORDINATE);
    let mut bytes = fs::read(&p).unwrap();
    bytes.resize(8 * 1024 * 1024, b' ');
    fs::write(&p, bytes).unwrap();
    // Multiple complete transactions exercise full WAL traversal in P0/P1.
    let journal = wal(&data, COORDINATE);
    let records = records(&journal);
    let mut repeated = Vec::new();
    for _ in 0..16 {
        repeated.extend(records.clone());
    }
    write_records(&journal, &repeated);
    let before = tree_bytes(data.path());
    let usage = h.memory_usage();
    // Audit is read-only and its real-time 25 ms fence/try_lock admission fail
    // closed (Changed/Busy = "retry") when this test is starved by a loaded host
    // or by parallel tests briefly holding the global collection gate. Retry only
    // those two documented transient outcomes; the final attempt must still be
    // Verified with every counter/pacing assertion below.
    let mut attempt = 0;
    let (report, clock) = loop {
        attempt += 1;
        let clock = Rc::new(FakeClock::default());
        let hook_clock = clock.clone();
        audit::HOOK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |stage| {
                if stage == 3 || stage == 2 {
                    audit::test_empty_tokens();
                    hook_clock.cpu.set(hook_clock.cpu.get() + 50_000_000);
                }
            }))
        });
        // Holding the runtime parser demonstrates audit does not borrow its mutex.
        let parser = h.parse.try_lock().unwrap();
        let report = audit::inspect_test_clock(
            &h,
            COORDINATE,
            Arc::new(AtomicBool::new(false)),
            clock.clone(),
        );
        drop(parser);
        audit::HOOK.with(|h| h.borrow_mut().take());
        if attempt < 5 && matches!(report.outcome, Outcome::Busy | Outcome::Changed) {
            continue;
        }
        break (report, clock);
    };
    assert_eq!(report.outcome, Outcome::Verified, "{report:?}");
    assert_eq!(
        (
            report.counters.fence_reads,
            report.counters.fence_decodes,
            report.counters.fence_sleeps
        ),
        (0, 0, 0)
    );
    assert_eq!(report.counters.fences, 2);
    assert!(report.counters.bytes[3] >= 16 * 1024 * 1024);
    assert!(report.counters.sleep_ns > 0);
    assert!(clock.wall.get() >= report.counters.cpu_ns * 5);
    assert!(
        report.counters.bytes.iter().sum::<u64>() as f64
            <= 8.0 * 1024.0 * 1024.0 * clock.wall.get() as f64 / 1e9 + 1024.0 * 1024.0
    );
    for i in 0..report.read_trace.len() {
        let mut bytes = 0u64;
        for &(t, n) in &report.read_trace[i..] {
            bytes += n as u64;
            assert!(
                bytes as f64
                    <= 8.0 * 1024.0 * 1024.0 * (t - report.read_trace[i].0) as f64 / 1e9
                        + 1024.0 * 1024.0
            );
        }
    }
    assert_eq!(tree_bytes(data.path()), before);
    assert_eq!(h.memory_usage(), usage);
}

#[test]
#[ignore = "A-3 large fixture runs once after coordinator resource coordination"]
fn boot_audit_a3_aapl_single_fixture() {
    let (data, h) = empty_store();
    let c = "candle-store/us/1m/AAPL.csv";
    let input = super::boot_fast_tests::profile_rows(&data, c, 106_635, 214);
    commit(&data, &h, c, &input).unwrap();
    drop(input);
    let other = "candle-store/us/D/MSFT.csv";
    let small = rows(&data, other, DAY);
    commit(&data, &h, other, &small).unwrap();
    let (go_tx, go_rx) = std::sync::mpsc::channel();
    let target = data.path().join(c);
    let root = data.path().to_path_buf();
    let writer = h.clone();
    let worker = std::thread::spawn(move || {
        go_rx.recv().unwrap();
        let start = Instant::now();
        let lock = crate::backfill_util::file_lock(&target);
        let guard = lock.try_lock().unwrap();
        drop(guard);
        let same_lock_us = start.elapsed().as_micros();
        let start = Instant::now();
        let permit = writer.try_new_write().unwrap();
        let path = root.join(other);
        let lock = crate::backfill_util::file_lock(&path);
        let _guard = lock.try_lock().unwrap();
        candle_wal::commit_new(&permit, root.to_str().unwrap(), &path, &small).unwrap();
        (same_lock_us, start.elapsed().as_micros())
    });
    audit::HOOK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |stage| {
            if stage == 0 {
                go_tx.send(()).unwrap();
            }
        }))
    });
    let usage = h.memory_usage();
    h.transient.reset_peak();
    let started = Instant::now();
    let report = audit::inspect(&h, c, Arc::new(AtomicBool::new(false)));
    audit::HOOK.with(|h| h.borrow_mut().take());
    let (same_lock_us, other_write_us) = worker.join().unwrap();
    assert_eq!(report.outcome, Outcome::Verified, "{report:?}");
    assert_eq!(h.memory_usage(), usage);
    eprintln!("AUDIT_A3 writer_same_lock_us={same_lock_us} other_write_us={other_write_us}");
    eprintln!("AUDIT_A3 elapsed_s={} cpu_ns={} bytes={:?} transient_peak={} fence_max_ns={} fence_overruns={}",started.elapsed().as_secs_f64(),report.counters.cpu_ns,report.counters.bytes,h.transient.peak(),report.counters.fence_max_ns,report.counters.fence_overruns);
}

fn record(data: &Temp, h: &Arc<StoreHandle>, c: &str) -> audit::Report {
    let context = audit::RecordContext::new("b1:fixture").unwrap();
    let _ = data;
    audit::test_record(
        h,
        c,
        Arc::new(AtomicBool::new(false)),
        Rc::new(FakeClock::default()),
        &context,
    )
}
#[test]
fn boot_audit_b1_durable_marker_crash_restart_and_coordinate_isolation() {
    use audit::Recording;
    let (data, h) = empty_store();
    let c = COORDINATE;
    let crash = "candle-store/us/D/GOOG.csv";
    let other = "candle-store/us/D/MSFT.csv";
    let input = rows(&data, c, DAY);
    commit(&data, &h, c, &input).unwrap();
    commit(&data, &h, crash, &rows(&data, crash, DAY)).unwrap();
    commit(&data, &h, other, &rows(&data, other, DAY)).unwrap();
    let (tx, sha) = candle_wal::test_committed_receipt(data.path().to_str().unwrap(), c);
    fs::write(data.path().join(c), b"private-corrupt-csv\n").unwrap();
    fs::write(data.path().join(crash), b"private-corrupt-csv\n").unwrap();
    let before = tree_bytes(data.path());
    let usage = h.memory_usage();
    let result = record(&data, &h, c);
    assert_eq!(
        (result.outcome, result.recording),
        (Outcome::Corruption, Recording::Recorded),
        "{result:?}"
    );
    let marker = data.path().join(format!("{c}.recovery-conflict"));
    let bytes = fs::read(&marker).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("private-corrupt-csv"));
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["schema"], "candle-audit-quarantine");
    assert_eq!(value["version"], 1);
    assert_eq!(value["coordinate"], c);
    assert_eq!(value["tx_id"], tx);
    assert_eq!(value["expected_sha"], sha);
    assert_eq!(value["error_class"], "audit_evidence_conflict");
    assert_eq!(value["source_kind"], "canonical_proof_raw");
    assert_eq!(value["cycle_id"], "b1:fixture");
    chrono::DateTime::parse_from_rfc3339(value["observed_at"].as_str().unwrap()).unwrap();
    assert_eq!(h.recovery_status()["pending_reasons"]["audit_evidence_conflict"], 1);
    assert_eq!(wf2_startup(&h).readiness()["ready"], true);
    assert_eq!(h.memory_usage(), usage);
    assert!(result.counters.marker_write_ns > 0);
    assert_eq!(result.counters.fence_reads, 0);
    // Simulate process loss exactly after durable publication, before pending.
    let pending_owner = h.clone();
    let crashed_coordinate = crash.to_string();
    audit::HOOK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |stage| {
            if stage == 4 {
                assert!(!pending_owner.projection_pending(&crashed_coordinate));
                panic!("fixture crash after durable marker");
            }
        }))
    });
    let crashed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| record(&data, &h, crash)));
    audit::HOOK.with(|hook| hook.borrow_mut().take());
    assert!(crashed.is_err());
    assert!(data
        .path()
        .join(format!("{crash}.recovery-conflict"))
        .exists());
    assert_eq!(h.memory_usage(), usage);
    for (path, bytes) in &before {
        assert_eq!(
            &fs::read(data.path().join(path)).unwrap(),
            bytes,
            "original changed: {path:?}"
        );
    }
    assert_eq!(tree_bytes(data.path()).len(), before.len() + 2);
    drop(h);
    let restarted = owner(&data);
    candle_wal::recover_startup(data.path().to_str().unwrap()).unwrap();
    assert_eq!(wf2_startup(&restarted).readiness()["ready"], true);
    assert_eq!(restarted.recovery_status()["pending_count"], 2);
    assert_eq!(
        crate::health_ready_response(
            serde_json::json!({"status":"ready"}),
            &wf2_startup(&restarted)
        )
        .status(),
        axum::http::StatusCode::OK
    );
    assert!(!candle_wal::readable(&data.path().join(c)));
    assert!(crate::candle_csv::read(&data.path().join(c)).is_err());
    assert!(!candle_wal::is_committed(data.path().to_str().unwrap(), c).unwrap());
    let before = tree_bytes(data.path());
    assert!(commit(&data, &restarted, c, &input).is_err());
    assert_eq!(tree_bytes(data.path()), before);
    commit(&data, &restarted, other, &rows(&data, other, DAY + 86400)).unwrap();
    assert!(candle_wal::is_committed(
        data.path().to_str().unwrap(),
        other
    ).unwrap());
    assert_eq!(wf2_startup(&restarted).readiness()["ready"], true);
}

#[test]
fn boot_audit_b1_sync_failure_global_hold_and_nonfindings() {
    use audit::Recording;
    let (data, h) = empty_store();
    let c = COORDINATE;
    commit(&data, &h, c, &rows(&data, c, DAY)).unwrap();
    let before = tree_bytes(data.path());
    let healthy = stable_fixture_report(&data, &h, || record(&data, &h, c));
    assert_eq!(
        (healthy.outcome, healthy.recording),
        (Outcome::Verified, Recording::NoFinding)
    );
    assert_eq!(tree_bytes(data.path()), before);
    let context = audit::RecordContext::new("b1:negative").unwrap();
    let cancelled = audit::test_record(
        &h,
        c,
        Arc::new(AtomicBool::new(true)),
        Rc::new(FakeClock::default()),
        &context,
    );
    assert_eq!(cancelled.outcome, Outcome::Cancelled);
    assert_eq!(tree_bytes(data.path()), before);
    let lock = crate::backfill_util::file_lock(&data.path().join(c));
    let guard = lock.try_lock().unwrap();
    assert_eq!(record(&data, &h, c).outcome, Outcome::Busy);
    drop(guard);
    assert_eq!(tree_bytes(data.path()), before);
    fs::write(data.path().join(c), b"broken\n").unwrap();
    paths::WRITE_FAULT
        .with(|f| *f.borrow_mut() = Some(("parent_fsync".into(), ".recovery-conflict".into())));
    let result = stable_fixture_report(&data, &h, || record(&data, &h, c));
    paths::WRITE_FAULT.with(|f| f.borrow_mut().take());
    assert_eq!(
        (result.outcome, result.recording),
        (Outcome::GlobalTrust, Recording::Unconfirmed)
    );
    assert!(data.path().join(format!("{c}.recovery-conflict")).exists());
    assert_eq!(h.recovery_status()["pending_reasons"]["audit_evidence_conflict"], 1);
    assert!(!candle_wal::readable(&data.path().join(c)));
    let other = "candle-store/us/D/MSFT.csv";
    commit(&data, &h, other, &rows(&data, other, DAY)).unwrap();
    assert_eq!(crate::candle_csv::read(&data.path().join(other)).unwrap()[0].candle, rows(&data, other, DAY)[0].candle);
    assert_eq!(wf2_startup(&h).readiness()["ready"], true);
    assert!(h.try_new_write().is_ok());
    assert_eq!(
        crate::health_ready_response(serde_json::json!({"status":"ready"}), &wf2_startup(&h))
            .status(),
        axum::http::StatusCode::OK
    );
    // Independent root trust failure cannot be down-scoped into quarantine.
    let (global, owner) = empty_store();
    commit(&global, &owner, c, &rows(&global, c, DAY)).unwrap();
    fs::write(
        global.path().join(paths::NAMESPACE).join("ACTIVE.json"),
        b"{",
    )
    .unwrap();
    let before = tree_bytes(global.path());
    let result = record(&global, &owner, c);
    assert_eq!(
        (result.outcome, result.recording),
        (Outcome::GlobalTrust, Recording::Unconfirmed)
    );
    assert_eq!(tree_bytes(global.path()), before);
    assert_eq!(owner.recovery_status()["pending_count"], 0);
    assert!(owner.check_startup_write().is_err());
    assert_eq!(wf2_startup(&owner).readiness()["ready"], false);
    assert!(owner.try_new_write().is_err());

    // B-S1: valid frame checksums and terminal tx, but a foreign PREPARE
    // coordinate. Descriptor/path and all other evidence remain untouched.
    let (mismatched, bound) = empty_store();
    let other = "candle-store/us/D/MSFT.csv";
    commit(&mismatched, &bound, c, &rows(&mismatched, c, DAY)).unwrap();
    commit(&mismatched, &bound, other, &rows(&mismatched, other, DAY)).unwrap();
    let journal = wal(&mismatched, c);
    let mut history = records(&journal);
    history
        .iter_mut()
        .rev()
        .find(|r| r["kind"] == "PREPARE")
        .unwrap()["coordinate"] = other.into();
    write_records(&journal, &history);
    let before = tree_bytes(mismatched.path());
    let observed = run(&mismatched, &bound);
    assert_eq!(observed.outcome, Outcome::GlobalTrust);
    assert_eq!(observed.recording, Recording::NotRequested);
    assert!(bound.check_startup_write().is_ok());
    assert_eq!(tree_bytes(mismatched.path()), before);
    let recorded = record(&mismatched, &bound, c);
    assert_eq!(
        (recorded.outcome, recorded.recording),
        (Outcome::GlobalTrust, Recording::Unconfirmed)
    );
    assert_eq!(recorded.counters.marker_write_ns, 0);
    assert_eq!(bound.recovery_status()["pending_count"], 1);
    assert_eq!(bound.recovery_status()["pending_reasons"]["audit_scope_conflict"], 1);
    assert!(!candle_wal::readable(&mismatched.path().join(c)));
    assert_eq!(crate::candle_csv::read(&mismatched.path().join(other)).unwrap()[0].candle, rows(&mismatched, other, DAY)[0].candle);
    assert_eq!(tree_bytes(mismatched.path()), before);
    let ready = wf2_startup(&bound).readiness();
    assert_eq!(ready["ready"], true);
    assert_eq!(
        crate::health_ready_response(serde_json::json!({"status":"ready"}), &wf2_startup(&bound))
            .status(),
        axum::http::StatusCode::OK
    );
    assert!(bound.try_new_write().is_ok());
}
