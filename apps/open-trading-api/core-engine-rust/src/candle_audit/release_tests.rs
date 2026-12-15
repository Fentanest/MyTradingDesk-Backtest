//! The approved R-1/R-2/R-3 flows, on the existing physical-v2/WAL fixture.
use super::*;
use crate::{candle_audit as audit, series_ledger_store::audit_release as release};
use std::{os::unix::fs::MetadataExt, process::Command, sync::atomic::AtomicBool};
const MONTHLY: &str = "candle-store/index/us/M/SPI@SPX.csv";
const OTHER: &str = "candle-store/us/D/MSFT.csv";
const CHILD: &str =
    "series_ledger_store::tests::inc_wal::audit_release_tests::audit_release_cli_process";
fn identity(path: &Path) -> Value {
    let m = fs::metadata(path).unwrap();
    serde_json::json!({"dev":m.dev(),"ino":m.ino()})
}
struct Case {
    data: Temp,
    case: Temp,
    manifest: Value,
    good: Vec<u8>,
    c: String,
}
impl Case {
    fn new(monthly: bool) -> Self {
        Self::fixture(monthly, false)
    }
    fn fixture(monthly: bool, empty: bool) -> Self {
        let (data, h) = empty_store();
        let c = if monthly { MONTHLY } else { COORDINATE };
        if monthly {
            let path = data
                .path()
                .join("shared/market-calendar/market-ledger.json");
            let mut ledger: crate::data_integrity_ledger::MarketCalendarLedger =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let template = ledger
                .entries
                .iter()
                .find(|e| e.market == "us")
                .unwrap()
                .clone();
            for n in 0..396 {
                let day = chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
                    + chrono::Duration::days(n);
                let mut entry = template.clone();
                entry.date = day.format("%Y%m%d").to_string();
                entry.proof.proof_id = format!("R-monthly-calendar:{day}");
                ledger.entries.push(entry);
            }
            fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        }
        let input = if empty {
            vec![]
        } else if monthly {
            let candles = (1..=12)
                .map(|m| {
                    crate::candle::Candle::new(
                        chrono::NaiveDate::from_ymd_opt(2025, m, 1)
                            .unwrap()
                            .and_hms_opt(0, 0, 0)
                            .unwrap()
                            .and_utc()
                            .timestamp(),
                        100.,
                        101.,
                        99.,
                        100.5,
                        10.,
                    )
                })
                .collect::<Vec<_>>();
            crate::candle_provenance::attribute_with(
                data.path().to_str().unwrap(),
                c,
                &candles,
                "M",
                vec![crate::candle_ingestion::ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: "t3518".into(),
                    http_status: 200,
                    response_at: "2026-01-04T23:00:00Z".into(),
                    raw_response: "{\"fixture\":\"R-monthly\"}".into(),
                    response_hash: sha(b"{\"fixture\":\"R-monthly\"}"),
                    request_hash: sha(c.as_bytes()),
                    end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
                    ..Default::default()
                }],
            )
            .unwrap()
        } else {
            rows(&data, c, DAY)
        };
        commit(&data, &h, c, &input).unwrap();
        commit(&data, &h, OTHER, &rows(&data, OTHER, DAY)).unwrap();
        let good = fs::read(data.path().join(c)).unwrap();
        fs::write(data.path().join(c), b"damaged\n").unwrap();
        // The audit's real-time 25 ms fence fails closed (Busy/Changed = "retry")
        // when this test is starved on a loaded host. Same contract and guard as
        // candle_audit/tests.rs `stable_fixture_report`: retry only while nothing
        // was recorded and the fixture bytes/recovery state are provably unchanged.
        let before = tree_bytes(data.path());
        let pending = h.recovery_status();
        let mut attempt = 0;
        let result = loop {
            attempt += 1;
            let result = audit::inspect_and_record(
                &h,
                c,
                Arc::new(AtomicBool::new(false)),
                &audit::RecordContext::new("R:synthetic").unwrap(),
            );
            if attempt < 5
                && result.recording != audit::Recording::Recorded
                && matches!(
                    result.outcome,
                    audit::Outcome::Busy | audit::Outcome::Changed
                )
            {
                assert!(
                    tree_bytes(data.path()) == before,
                    "cannot retry changed fixture bytes"
                );
                assert_eq!(h.recovery_status(), pending, "cannot retry changed recovery state");
                eprintln!("stable fixture retry={attempt}: {result:?}");
                std::thread::yield_now();
                continue;
            }
            break result;
        };
        assert_eq!(
            result.recording,
            audit::Recording::Recorded,
            "{result:?}"
        );
        fs::write(
            data.path().join("candle-ingestion/collectors-paused.json"),
            b"{}",
        )
        .unwrap();
        let case = Temp::new();
        let mut preservation = Vec::new();
        for (n, (path, bytes)) in tree_bytes(data.path()).iter().enumerate() {
            let source = format!("saved-{n}");
            fs::write(case.path().join(&source), bytes).unwrap();
            preservation.push(serde_json::json!({"original_path":path,"path":source,"bytes":bytes.len(),"sha256":sha(bytes)}));
        }
        fs::write(case.path().join("good-canonical"), &good).unwrap();
        preservation.push(serde_json::json!({"original_path":"restore-input/canonical.csv","path":"good-canonical","bytes":good.len(),"sha256":sha(&good)}));
        for path in ["revision", "error-log", "preservation-complete"] {
            fs::write(
                case.path().join(path),
                b"synthetic operator attestation; not production",
            )
            .unwrap();
        }
        let record = |path: &str| serde_json::json!({"path":path,"sha256":sha(b"synthetic operator attestation; not production")});
        let marker_path = data.path().join(format!("{c}.recovery-conflict"));
        let marker: Value = serde_json::from_slice(&fs::read(&marker_path).unwrap()).unwrap();
        let ns = data.path().join(paths::NAMESPACE);
        let owner: Value =
            serde_json::from_slice(&fs::read(ns.join("OWNER.json")).unwrap()).unwrap();
        let manifest = serde_json::json!({"schema":"candle-audit-release","version":1,"case_id":"R-test","executor":"synthetic-orchestrator","approval_ref":"synthetic-only:no-operational-approval","approved_at":"2026-11-01T00:00:00Z",
            "approval_scope":{"coordinate":c,"restore_files":[c],"marker":format!("{c}.recovery-conflict")},
            "target":{"root_realpath":data.path(),"root":identity(data.path()),"namespace":identity(&ns),"owner_lock":identity(&ns.join("OWNER.lock")),"owner_sha256":sha(&fs::read(ns.join("OWNER.json")).unwrap()),"installation_id":owner["installation_id"]},
            "target_revision":"d4ab9c9afc38e43fe8035a9d9fbf0b05f5dc5230","execution_revision":"d4ab9c9afc38e43fe8035a9d9fbf0b05f5dc5230","tool_sha256":sha(&fs::read(std::env::current_exe().unwrap()).unwrap()),
            "revision_evidence":record("revision"),"error_log":record("error-log"),"marker":marker,"marker_identity":identity(&marker_path),"marker_sha256":sha(&fs::read(&marker_path).unwrap()),
            "case_dir_realpath":case.path(),"case_dir":identity(case.path()),"preservation":preservation,"absent_originals":[],"preservation_complete":{"record":record("preservation-complete"),"completed_at":"2026-11-01T00:00:00Z","executor":"synthetic-orchestrator"},
            "restore_files":[{"source":"good-canonical","destination":c,"bytes":good.len(),"sha256":sha(&good),"before_sha256":sha(b"damaged\n"),"reference_proof_id":null,"affected_coordinates":[c]}]});
        drop(h);
        Self {
            data,
            case,
            manifest,
            good,
            c: c.into(),
        }
    }
    fn args(&self, name: &str, mode: &[&str]) -> Vec<String> {
        let encoded = serde_json::to_vec(&self.manifest).unwrap();
        let mpath = self.case.path().join(format!("{name}.manifest.json"));
        fs::write(&mpath, &encoded).unwrap();
        let mut args = vec![
            "audit-release".into(),
            "--data-root".into(),
            self.data.path().to_str().unwrap().into(),
            "--coordinate".into(),
            self.c.clone(),
            "--manifest".into(),
            mpath.to_str().unwrap().into(),
            "--manifest-sha256".into(),
            sha(&encoded),
            "--receipt-out".into(),
            self.case
                .path()
                .join(format!("{name}.receipt.jsonl"))
                .to_str()
                .unwrap()
                .into(),
        ];
        args.extend(mode.iter().map(|s| s.to_string()));
        args
    }
    fn cli(&self, name: &str, mode: &[&str], expected: i32, fault: &str) {
        let args = self.args(name, mode);
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--nocapture", "--test-threads=1"])
            .env("R_CLI_ARGS", serde_json::to_string(&args).unwrap())
            .env("R_CLI_EXPECT", expected.to_string())
            .env("R_CLI_FAULT", fault)
            .output()
            .unwrap();
        println!(
            "R-CLI {name} expected={expected} harness_exit={}",
            output.status
        );
        for line in String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.starts_with("test result:") && !line.starts_with("running "))
        {
            println!("{line}");
        }
        print!("{}", String::from_utf8_lossy(&output.stderr));
        if let Some(out) = std::env::var_os("R_TEST_ARTIFACTS") {
            let dest = PathBuf::from(out).join(self.data.path().file_name().unwrap());
            fs::create_dir_all(&dest).unwrap();
            for suffix in ["manifest.json", "receipt.jsonl"] {
                let source = self.case.path().join(format!("{name}.{suffix}"));
                if source.exists() {
                    fs::copy(&source, dest.join(source.file_name().unwrap())).unwrap();
                }
            }
        }
        assert!(output.status.success(), "CLI child failed");
    }
    fn receipt(&self, name: &str) -> Vec<Value> {
        fs::read_to_string(self.case.path().join(format!("{name}.receipt.jsonl")))
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }
    fn restore(&self) {
        self.cli(
            "restore",
            &["--restore-only", "--restore-file", &self.c],
            0,
            "",
        );
        assert_eq!(fs::read(self.data.path().join(&self.c)).unwrap(), self.good);
        assert!(self
            .data
            .path()
            .join(format!("{}.recovery-conflict", self.c))
            .exists());
    }
}
#[test]
fn audit_release_cli_process() {
    let Ok(raw) = std::env::var("R_CLI_ARGS") else {
        return;
    };
    let args: Vec<String> = serde_json::from_str(&raw).unwrap();
    let fault = std::env::var("R_CLI_FAULT").unwrap();
    if fault == "replace-marker" {
        let root = PathBuf::from(&args[2]);
        let coordinate = args[4].clone();
        release::BEFORE_UNLINK.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                let path = root.join(format!("{coordinate}.recovery-conflict"));
                let new = path.with_extension("replacement");
                fs::write(&new, fs::read(&path).unwrap()).unwrap();
                fs::rename(new, path).unwrap();
            }))
        });
    } else if !fault.is_empty() {
        release::FAULT.with(|f| *f.borrow_mut() = Some(fault));
    }
    let code = crate::series_ledger_store::tool::run(args);
    assert_eq!(
        code,
        std::env::var("R_CLI_EXPECT")
            .unwrap()
            .parse::<i32>()
            .unwrap()
    );
}
struct NoBackfill;
impl crate::historical_reader::BackfillSink for NoBackfill {
    fn submit(
        &self,
        _: crate::historical_reader::BackfillRequest,
    ) -> std::result::Result<(), String> {
        panic!("unexpected provider/backfill")
    }
}
#[test]
fn boot_audit_r1_restore_release_restart_and_consumers() {
    let case = Case::new(true);
    let root = case.data.path().to_str().unwrap();
    let other = fs::read(case.data.path().join(OTHER)).unwrap();
    let other_wal = fs::read(wal(&case.data, OTHER)).unwrap();
    let mut restored_tree = tree_bytes(case.data.path());
    restored_tree.insert(PathBuf::from(&case.c), case.good.clone());
    case.restore();
    assert_eq!(
        tree_bytes(case.data.path()),
        restored_tree,
        "restore touched only the approved file"
    );
    let before = tree_bytes(case.data.path());
    case.cli("dry", &[], 0, "");
    assert_eq!(tree_bytes(case.data.path()), before);
    let receipt = case.receipt("dry");
    let measured = &receipt
        .iter()
        .find(|r| r["stage"] == "verified_diagnostic")
        .unwrap()["details"];
    assert_eq!(measured["rows_verified"], 12);
    assert_eq!(measured["proof_count"], 1);
    assert_eq!(measured["raw_count"], 1);
    assert_eq!(measured["actual_canonical_sha256"], sha(&case.good));
    for file in measured["files"].as_array().unwrap() {
        let bytes = fs::read(case.data.path().join(file["path"].as_str().unwrap())).unwrap();
        assert_eq!(file["sha256"], sha(&bytes));
        assert_eq!(file["bytes"], bytes.len());
    }
    case.cli("apply", &["--apply"], 0, "");
    assert_eq!(
        tree_bytes(case.data.path()),
        restored_tree,
        "diagnostic apply preserves every root file"
    );
    assert!(case
        .data
        .path()
        .join(format!("{}.recovery-conflict", case.c))
        .exists());
    let apply = case.receipt("apply");
    assert!(apply.iter().any(|r| r["stage"] == "verified_diagnostic"));
    assert_eq!(apply.last().unwrap()["details"]["marker_retained"], true);
    assert_eq!(apply.last().unwrap()["stage"], "final");
    // Every release child has exited; no pre-restart Arc/lease/view survives.
    let h = owner(&case.data);
    candle_wal::recover_startup(root).unwrap();
    assert!(!h.projection_pending(&case.c));
    assert!(h.check_startup_write().is_ok());
    assert_eq!(wf2_startup(&h).readiness()["ready"], true);
    assert!(candle_wal::is_committed(root, &case.c).unwrap());
    let view = h.try_read_view().unwrap();
    assert_eq!(
        candle_wal::new_projection(root, &case.c, &view).unwrap(),
        ProjectionCheck::Satisfied
    );
    drop(view);
    use crate::historical_reader::{
        self as history, AssetClass, HistoricalAuthorityProof, HistoricalCandleCache,
        HistoricalKey, HistoricalReadSnapshot,
    };
    let key = HistoricalKey {
        asset: AssetClass::IndexUs,
        market: "us".into(),
        symbol: "SPI@SPX".into(),
        timeframe: "M".into(),
        physical_id: None,
        identity_map_revision: None,
    };
    let snapshot = HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(root).unwrap());
    let cache = HistoricalCandleCache::new();
    let read = || {
        history::read_required(root, key.clone(), None, None, &NoBackfill)
            .map_err(|e| e.to_string())
    };
    let cold = cache
        .load_required(root, key.clone(), "R", None, None, &snapshot, read)
        .unwrap();
    assert_eq!(cold.len(), 12);
    let warm = cache
        .load_required(root, key, "R", None, None, &snapshot, || {
            panic!("warm cache unexpectedly reloads")
        })
        .unwrap();
    assert_eq!(warm.len(), 12);
    crate::series_fetch::audit_release_test_cycle_read(
        case.data.path().join(&case.c),
        warm.to_vec(),
    );
    let script = r#"import asyncio,sys
from pathlib import Path
from datetime import date, datetime, UTC
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.index_year import read_years
import httpx
root=Path(sys.argv[1]); path=root/'candle-store/index/us/M/SPI@SPX.csv'
def reject(request): raise AssertionError('unexpected network')
store=HistoricalCandleStore(root,'http://unused',transport=httpx.MockTransport(reject))
bars=asyncio.run(store.fetch_index(market='us',symbol='spx',timeframe='1mo',start_date=date(2025,1,1),end_date=date(2025,12,31)))
assert len(bars)==12,len(bars)
years=read_years(path); assert len(years)==1
print('R-1 LEAN historical=12 year=1 direct; network=0')
"#;
    let backtester = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../backtester");
    let repo_venv = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../.venv-tests/bin/python");
    let python = [
        std::env::var_os("R_TEST_PYTHON").map(PathBuf::from),
        std::env::var_os("MTD_TEST_PYTHON").map(PathBuf::from),
        Some(repo_venv),
        Some(backtester.join(".venv/bin/python")),
    ]
    .into_iter()
    .flatten()
    .find(|p| p.exists());
    let python = match python {
        Some(python) => python,
        None => {
            // A bare system python3 without httpx makes this fixture fail as if
            // the release script were broken; stop with the actual prerequisite.
            let fallback = PathBuf::from("python3");
            let usable = Command::new(&fallback)
                .args(["-c", "import httpx"])
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false);
            assert!(
                usable,
                "사전 조건 미충족: 시험 Python 을 찾지 못했습니다. R_TEST_PYTHON 또는 \
                 MTD_TEST_PYTHON 으로 httpx 가 설치된 Python 을 지정하거나 <저장소 본 checkout>/.venv-tests/bin/python 을 준비하세요."
            );
            fallback
        }
    };
    let output = Command::new(python)
        .args(["-c", script, root])
        .env("PYTHONPATH", &backtester)
        .output()
        .unwrap();
    println!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success());
    drop(warm);
    drop(cold);
    drop(cache);
    drop(snapshot);
    // Commit is outside the release interval; maintenance pause is resumed
    // only by this fixture's explicit post-recovery operator action.
    fs::remove_file(
        case.data
            .path()
            .join("candle-ingestion/collectors-paused.json"),
    )
    .unwrap();
    let current = crate::candle_csv::read(&case.data.path().join(&case.c)).unwrap();
    let old = candle_wal::test_committed_receipt(root, &case.c).0;
    commit(&case.data, &h, &case.c, &current).unwrap();
    let new = candle_wal::test_committed_receipt(root, &case.c).0;
    assert_ne!(old, new);
    assert!(candle_wal::is_committed(root, &case.c).unwrap());
    assert_eq!(fs::read(case.data.path().join(OTHER)).unwrap(), other);
    assert_eq!(fs::read(wal(&case.data, OTHER)).unwrap(), other_wal);
    assert!(candle_wal::is_committed(root, OTHER).unwrap());
    println!("R-1 release interval root writes: restore=[canonical,sibling temp]; dry=[]; apply=[]; recovery/commit separate; other bytes/WAL unchanged");
}
#[test]
fn boot_audit_r2_refusals_and_marker_preservation() {
    let mut case = Case::new(false);
    let before = tree_bytes(case.data.path());
    case.cli("corrupt", &["--apply"], 11, "");
    assert_eq!(tree_bytes(case.data.path()), before);
    let approved = case.manifest.clone();
    case.manifest["target"]["root"]["ino"] = serde_json::json!(0);
    case.cli("wrong-root", &["--apply"], 12, "");
    case.manifest = approved;
    let h = owner(&case.data);
    case.cli(
        "busy-restore",
        &["--restore-only", "--restore-file", &case.c],
        10,
        "",
    );
    case.cli("busy-apply", &["--apply"], 10, "");
    assert!(!case.case.path().join("busy-restore.receipt.jsonl").exists());
    assert!(!case.case.path().join("busy-apply.receipt.jsonl").exists());
    assert_eq!(tree_bytes(case.data.path()), before);
    drop(h);
    case.restore();
    let restored = tree_bytes(case.data.path());
    let pause = case
        .data
        .path()
        .join("candle-ingestion/collectors-paused.json");
    fs::remove_file(&pause).unwrap();
    case.cli("no-pause", &["--apply"], 11, "");
    assert!(case
        .data
        .path()
        .join(format!("{}.recovery-conflict", case.c))
        .exists());
    fs::write(pause, b"{}").unwrap();
    case.cli("output-before", &["--apply"], 11, "verified_diagnostic");
    assert_eq!(tree_bytes(case.data.path()), restored);
    case.cli("diagnostic", &["--apply"], 0, "delete_parent_sync");
    assert_eq!(tree_bytes(case.data.path()), restored);
    assert_eq!(case.receipt("diagnostic").last().unwrap()["details"]["marker_retained"], true);
    // An actual, otherwise valid empty WAL/Bound/canonical goes through Rows
    // and returns 0; the release must reject it, rather than generic Verified.
    let empty = Case::fixture(false, true);
    empty.restore();
    let before_empty = tree_bytes(empty.data.path());
    empty.cli("zero-rows", &["--apply"], 11, "");
    assert_eq!(tree_bytes(empty.data.path()), before_empty);
    let empty_receipt = empty.receipt("zero-rows");
    let actual_zero = &empty_receipt
        .iter()
        .find(|r| r["stage"] == "verification_failed")
        .unwrap()["details"];
    assert_eq!(actual_zero["rows_verified"], 0);
    assert_eq!(actual_zero["verification_complete"], false);
    println!("R-2 actual authority rows=0: release refused 11 and retained marker");
}
#[test]
fn boot_audit_r3_capability_and_marker_swap() {
    let case = Case::new(false);
    case.restore();
    let h = owner(&case.data);
    // Isolate the marker gate from the earlier maintenance-pause gate.
    let pause = case.data.path().join("candle-ingestion/collectors-paused.json");
    let pause_bytes = fs::read(&pause).unwrap();
    fs::remove_file(&pause).unwrap();
    let before = tree_bytes(case.data.path());
    assert_eq!(
        audit::inspect(&h, &case.c, Arc::new(AtomicBool::new(false))).outcome,
        audit::Outcome::Nonterminal
    );
    assert_eq!(tree_bytes(case.data.path()), before);
    fs::write(&pause, pause_bytes).unwrap();
    let before = tree_bytes(case.data.path());
    drop(h);
    case.cli("marker-swap", &["--apply"], 12, "replace-marker");
    assert_eq!(tree_bytes(case.data.path()), before);
    println!("R-3 normal inspect Nonterminal; apply marker replacement rejected before unlink; root bytes unchanged");
}

#[test]
fn r2_release_retries_only_unchanged_transient_inputs_and_marks_exhaustion() {
    use std::sync::atomic::{AtomicUsize,Ordering};
    let c=Case::new(false);
    fs::write(c.data.path().join(&c.c),&c.good).unwrap();
    let before=tree_bytes(c.data.path());
    let calls=Arc::new(AtomicUsize::new(0));let observed=calls.clone();
    release::VERIFY_ATTEMPT.with(|h| *h.borrow_mut()=Some(Box::new(move |attempt,cap,evidence| {
        observed.fetch_add(1,Ordering::SeqCst);
        if attempt==1 {
            return crate::candle_store::collection_gate::test_with_audit_map_locked(|| audit::inspect_release(cap,evidence));
        }
        if attempt==2 {
            audit::HOOK.with(|h| *h.borrow_mut()=Some(Box::new(|stage| {
                if stage==5 {std::thread::sleep(std::time::Duration::from_millis(35));}
            })));
        }
        let report=audit::inspect_release(cap,evidence);
        audit::HOOK.with(|h|h.borrow_mut().take());report
    })));
    let code=release::run(c.args("transient-success",&[]).into_iter().skip(1));
    release::VERIFY_ATTEMPT.with(|h|h.borrow_mut().take());
    assert_eq!(code,0);assert!(calls.load(Ordering::SeqCst)>=3 && calls.load(Ordering::SeqCst)<=5);
    let records=c.receipt("transient-success");
    assert!(records.iter().any(|r|r["stage"]=="verification_retry" && r["details"]["outcome"]=="Busy"));
    assert!(records.iter().any(|r|r["stage"]=="verification_retry" && r["details"]["outcome"]=="Changed"));
    assert_eq!(tree_bytes(c.data.path()),before);

    let calls=Arc::new(AtomicUsize::new(0));let observed=calls.clone();
    release::VERIFY_ATTEMPT.with(|h| *h.borrow_mut()=Some(Box::new(move |_,cap,evidence| {
        observed.fetch_add(1,Ordering::SeqCst);
        crate::candle_store::collection_gate::test_with_audit_map_locked(|| audit::inspect_release(cap,evidence))
    })));
    let code=release::run(c.args("transient-exhausted",&[]).into_iter().skip(1));
    release::VERIFY_ATTEMPT.with(|h|h.borrow_mut().take());
    assert_eq!(code,11);assert_eq!(calls.load(Ordering::SeqCst),5);
    let records=c.receipt("transient-exhausted");
    let failed=records.iter().find(|r|r["stage"]=="failed").unwrap();
    assert_eq!(failed["details"]["retryable"],true);
    assert!(failed["details"]["detail"].as_str().unwrap().contains("다시 실행"));
    assert_eq!(tree_bytes(c.data.path()),before);
}

#[test]
fn r2_release_refuses_retry_after_actual_input_or_recovery_change() {
    use std::sync::atomic::{AtomicUsize,Ordering};
    for change_recovery in [false,true] {
        let c=Case::new(false);
        fs::write(c.data.path().join(&c.c),&c.good).unwrap();
        let before=tree_bytes(c.data.path());let path=c.data.path().join(&c.c);
        let calls=Arc::new(AtomicUsize::new(0));let observed=calls.clone();
        release::VERIFY_ATTEMPT.with(|h| *h.borrow_mut()=Some(Box::new(move |_,cap,evidence| {
            observed.fetch_add(1,Ordering::SeqCst);
            let report=crate::candle_store::collection_gate::test_with_audit_map_locked(|| audit::inspect_release(cap,evidence));
            if change_recovery {cap.handle().set_projection_pending(OTHER,Some("test changed recovery"));}
            else {fs::write(&path,b"changed actual input\n").unwrap();}
            report
        })));
        let code=release::run(c.args("changed-input",&[]).into_iter().skip(1));
        release::VERIFY_ATTEMPT.with(|h|h.borrow_mut().take());
        assert_eq!(code,12);assert_eq!(calls.load(Ordering::SeqCst),1);
        let records=c.receipt("changed-input");
        assert!(!records.iter().any(|r|r["stage"]=="verification_retry"));
        assert_eq!(records.last().unwrap()["details"]["retryable"],false);
        assert!(records.last().unwrap()["details"]["detail"].as_str().unwrap().contains("retry refused"));
        if change_recovery {assert_eq!(tree_bytes(c.data.path()),before);}
        else {assert_eq!(fs::read(c.data.path().join(&c.c)).unwrap(),b"changed actual input\n");}
        assert!(c.data.path().join(format!("{}.recovery-conflict",c.c)).exists());
    }
}

#[test]
fn r2_release_initial_binding_keeps_real_fence_and_bounded_retry_guidance() {
    use std::sync::atomic::{AtomicUsize,Ordering};
    let c=Case::new(false);
    fs::write(c.data.path().join(&c.c),&c.good).unwrap();
    let before=tree_bytes(c.data.path());
    let calls=Arc::new(AtomicUsize::new(0));let observed=calls.clone();
    audit::HOOK.with(|hook|*hook.borrow_mut()=Some(Box::new(move |stage| {
        if stage==5 {observed.fetch_add(1,Ordering::SeqCst);std::thread::sleep(std::time::Duration::from_millis(35));}
    })));
    let code=release::run(c.args("binding-timeout",&[]).into_iter().skip(1));
    audit::HOOK.with(|hook|hook.borrow_mut().take());
    assert_eq!(code,11);assert_eq!(calls.load(Ordering::SeqCst),5);
    assert_eq!(tree_bytes(c.data.path()),before);
    assert!(!c.case.path().join("binding-timeout.receipt.jsonl").exists());
}
