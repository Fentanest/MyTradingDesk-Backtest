//! BT-BOOT-FAST minimum synthetic gate: no production data or broker network.
use super::*;
use crate::{boot_recovery_metrics::Capture, candle_authority};
use std::time::Instant;

pub(super) fn profile_rows(data: &Temp, c: &str, n: usize, pages: usize) -> Vec<Row> {
    let candles: Vec<_> = (0..n)
        .map(|i| {
            crate::candle::Candle::new(
                utc("2009-01-05T14:00:00Z") + i as i64 * 60,
                100.25,
                101.75,
                99.125,
                100.875,
                12345.0,
            )
        })
        .collect();
    let pages = (0..pages)
        .map(|i| {
            let raw = serde_json::json!({"page":i,"payload":"x".repeat(67_650)}).to_string();
            crate::candle_ingestion::ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "boot-fast-fixture".into(),
                response_hash: sha(raw.as_bytes()),
                raw_response: raw,
                request_hash: sha(format!("synthetic:{c}:{i}").as_bytes()),
                end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
                ..Default::default()
            }
        })
        .collect();
    crate::candle_provenance::attribute_with(
        data.path().to_str().unwrap(),
        c,
        &candles,
        "1m",
        pages,
    )
    .unwrap()
}
fn cpu_ns() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) },
        0
    );
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}
#[test]
fn boot_fast_projection_matches_frozen_projector_for_ordered_and_unordered_dates() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let c = "candle-store/us/1m/PROJECTION.csv";
    let rows = profile_rows(&data, c, 4, 1);
    let calendar =
        crate::data_integrity_ledger::cached_market_calendar(data.path().to_str().unwrap())
            .unwrap();
    let mut unordered = vec![
        rows[2].clone(),
        rows[0].clone(),
        rows[2].clone(),
        rows[1].clone(),
    ];
    // Cross a date boundary, then return to the previous date. Hash/ordinal
    // duplicates must survive the bounded fallback without becoming a set.
    unordered[0].candle.ts += 86400;
    unordered[0].seal();
    for input in [&rows, &unordered] {
        let old = crate::data_integrity_ledger::baseline_project_wal_image_with_calendar(
            data.path().to_str().unwrap(),
            c,
            None,
            input,
            None,
            &calendar,
            false,
        )
        .unwrap();
        let new = crate::data_integrity_ledger::project_wal_image_with_calendar(
            data.path().to_str().unwrap(),
            c,
            None,
            input,
            None,
            &calendar,
            false,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(old).unwrap(),
            serde_json::to_value(new).unwrap()
        );
    }
    assert_eq!(handle.memory_usage().1, 0);
}

#[test]
fn boot_fast_reverse_dates_use_global_windows_not_per_date_reads() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let root = data.path().to_str().unwrap();
    let c = "candle-store/us/1m/REVERSE.csv";
    let input: Vec<_> = (0..32)
        .rev()
        .map(|day| {
            Row::legacy(crate::candle::Candle::new(
                utc("2009-01-05T14:00:00Z") + day * 86400,
                100.,
                101.,
                99.,
                100.,
                1.,
            ))
        })
        .collect();
    let csv = input.iter().map(Row::encode).collect::<String>();
    let path = data.path().join(c);
    write(&path, csv.as_bytes());
    let calendar = crate::data_integrity_ledger::cached_market_calendar(root).unwrap();
    let expected = crate::data_integrity_ledger::baseline_project_wal_image_with_calendar(
        root, c, None, &input, None, &calendar, false,
    )
    .unwrap();
    let capture = Capture::start(false);
    let mut source = candle_authority::Rows::open(root, &path, &sha(csv.as_bytes())).unwrap();
    let summary = crate::data_integrity_ledger::summarize_wal_rows(root, c, &mut source).unwrap();
    // One failed fast pass, one date-directory pass, one hash window, one
    // distinct proof window. Increasing D here must not increase scan count.
    assert_eq!(
        capture.counts().bytes[crate::boot_recovery_metrics::Source::Csv as usize],
        4 * csv.len() as u64
    );
    let actual = crate::data_integrity_ledger::project_wal_summary_with_calendar(
        root, c, None, &summary, None, &calendar, false,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(actual).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
    drop(summary);
    assert_eq!(handle.memory_usage().1, 0);
}

#[test]
fn boot_fast_aapl_commit_performance_gate() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let root = data.path().to_str().unwrap();
    let c = "candle-store/us/1m/AAPL.csv";
    let input = profile_rows(&data, c, 106_635, 214);
    commit(&data, &handle, c, &input).unwrap();
    assert_applied(&data, &handle, c);
    let path = data.path().join(c);
    let csv = fs::read(&path).unwrap();
    let proof_path = crate::candle_provenance::path(root, &input[0].proof_id);
    let proof_bytes = fs::metadata(&proof_path).unwrap().len();
    // Reproduce the old row/CSV + proof reservation failure without claiming
    // that an early failed old commit is a completed latency baseline.
    let old_rows = (input.len() + 1).next_power_of_two()
        * (std::mem::size_of::<Row>()
            + 3 * std::mem::size_of::<String>()
            + 8 * std::mem::size_of::<usize>())
        + 2 * csv.len();
    {
        let _old = handle.transient.reserve(old_rows + csv.len()).unwrap();
        let view = handle.try_read_view().unwrap();
        let failure = crate::candle_provenance::baseline_verify_impl(root, c, &input, Some(&view))
            .unwrap_err();
        assert_eq!(
            failure.downcast_ref::<StoreError>().unwrap().kind,
            ErrorKind::CapacityExceeded
        );
        println!(
            "BOOT_FAST_BASELINE_FAILURE old_csv_row_charge={} error={}",
            old_rows + csv.len(),
            failure
        );
    }
    let view = handle.try_read_view().unwrap();
    let baseline = Capture::start(false);
    let start = Instant::now();
    let cpu = cpu_ns();
    candle_wal::baseline_commit_validation(root, &path, &input, &view).unwrap();
    let old_cpu = cpu_ns() - cpu;
    let old_wall = start.elapsed();
    let old = baseline.counts();
    drop(baseline);
    drop(view);
    handle.transient.reset_peak();
    let measured = Capture::start(false);
    let start = Instant::now();
    let cpu = cpu_ns();
    commit(&data, &handle, c, &input).unwrap();
    let new_cpu = cpu_ns() - cpu;
    let new_wall = start.elapsed();
    let new = measured.counts();
    drop(measured);
    let peak = handle.transient.peak();
    let old_bytes: u64 = old.bytes.iter().sum();
    let new_bytes: u64 = new.bytes.iter().sum();
    let time_ratio = new.validation_ns as f64 / old.validation_ns as f64;
    let byte_ratio = new_bytes as f64 / old_bytes as f64;
    println!("BOOT_FAST_GATE rows={} csv_bytes={} proof_bytes={} pages=214 old_validation_ns={} new_validation_ns={} time_ratio={} old_read_bytes={} new_read_bytes={} byte_ratio={} old_read_sources={:?} new_read_sources={:?} old_cpu_ns={} new_cpu_ns={} old_harness_wall_ns={} new_commit_wall_ns={} old_span_calls={} new_span_calls={} verification_workspace={} shared_peak={} final_reserved={}",
        input.len(),csv.len(),proof_bytes,old.validation_ns,new.validation_ns,time_ratio,old_bytes,new_bytes,byte_ratio,old.bytes,new.bytes,old_cpu,new_cpu,old_wall.as_nanos(),new_wall.as_nanos(),old.validation_calls,new.validation_calls,candle_authority::WORKSPACE,peak,handle.memory_usage().1);
    assert!(old.validation_ns > 0 && old_bytes > 0);
    // Mandatory owner stop line. No tuning/retry after a failed gate.
    assert!(
        time_ratio <= 2.0 && byte_ratio <= 2.0,
        "STOP BT-BOOT-FAST-IMPL1: approved performance gate exceeded"
    );
    assert!(peak <= 128 * 1024 * 1024);
    assert_eq!(handle.memory_usage().1, 0);
    assert_applied(&data, &handle, c);
    assert_eq!(csv, fs::read(&path).unwrap());
    // The same maximum profile must also recover a genuinely unapplied COMMIT.
    stage_pending(&data, c, &input);
    candle_wal::recover_all(root).unwrap();
    assert_applied(&data, &handle, c);
    assert_eq!(csv, fs::read(&path).unwrap());
    assert_eq!(handle.memory_usage().1, 0);
}

#[test]
fn boot_fast_overlapping_aapl_aaoi_verifiers_allow_small_write() {
    let (data, handle) = empty_store();
    weekday_calendar(&data, "20120103");
    let root = data.path().to_str().unwrap();
    let a = "candle-store/us/1m/AAPL.csv";
    let b = "candle-store/us/1m/AAOI.csv";
    let small = "candle-store/us/1m/SMALL.csv";
    let input_a = profile_rows(&data, a, 106_635, 214);
    let input_b = profile_rows(&data, b, 97_964, 196);
    let tiny = profile_rows(&data, small, 2, 1);
    commit(&data, &handle, small, &tiny).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(3));
    handle.transient.reset_peak();
    std::thread::scope(|scope| {
        for (coordinate, input) in [(a, &input_a), (b, &input_b)] {
            let barrier = barrier.clone();
            scope.spawn(move || {
                candle_authority::VERIFY_BARRIER.with(|slot| *slot.borrow_mut() = Some(barrier));
                candle_authority::verify(
                    root,
                    coordinate,
                    &mut candle_authority::Rows::Slice(input),
                    None,
                )
                .unwrap();
            });
        }
        barrier.wait();
        assert_eq!(handle.memory_usage().1, 2 * candle_authority::WORKSPACE);
        commit(&data, &handle, small, &tiny).unwrap();
        println!(
            "BOOT_FAST_CONCURRENCY overlap_reserved={} shared_peak={}",
            handle.memory_usage().1,
            handle.transient.peak()
        );
        barrier.wait();
    });
    assert_eq!(handle.memory_usage().1, 0);
    assert!(handle.transient.peak() <= 128 * 1024 * 1024);
    // Both small and large verifications reserve the same constant workspace.
    for (coordinate, input) in [(small, &tiny), (a, &input_a)] {
        handle.transient.reset_peak();
        candle_authority::verify(
            root,
            coordinate,
            &mut candle_authority::Rows::Slice(input),
            None,
        )
        .unwrap();
        assert_eq!(handle.transient.peak(), candle_authority::WORKSPACE);
    }
}
