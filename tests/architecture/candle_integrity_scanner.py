from __future__ import annotations

import importlib.util
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/scan-candle-integrity.py"
REPAIR = ROOT / "scripts/repair-candle-integrity.py"
BUCKET_REPAIR = ROOT / "scripts/repair-candle-bucket-duplicates.py"


def _module():
    spec = importlib.util.spec_from_file_location("scan_candle_integrity", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def _repair_module():
    spec = importlib.util.spec_from_file_location("repair_candle_integrity", REPAIR)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def _bucket_repair_module():
    spec = importlib.util.spec_from_file_location("repair_candle_bucket_duplicates", BUCKET_REPAIR)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def test_scanner_recurses_new_asset_families_and_classifies_required_failures(tmp_path: Path):
    module = _module()
    valid = "86400,10,12,9,11,0\n172800,11,13,10,12,1\n"
    for relative in (
        "equity/krx/D/005930.csv",
        "index/krx/D/001.csv",
        "derivatives/cme/D/NQU26.csv",
        "bonds/bond_yield_indicator/kr/D/KR_BOND_10Y.csv",
    ):
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(valid, encoding="utf-8")
    bad = tmp_path / "equity/us/D/BAD.csv"
    bad.parent.mkdir(parents=True, exist_ok=True)
    bad.write_text(
        "86400,10,12,9,11,0\n"
        "172800,-10,12,9,11,0\n"
        "259200,11,10,9,11,1\n"
        "345600,10,12,9,11,-1\n"
        "259200,10,12,9,11,0\n",
        encoding="utf-8",
    )
    report = module.scan(tmp_path, 20)
    assert report["scanned_files"] == 5
    assert report["anomaly_rows"] == 4
    assert report["by_reason"] == {
        "negative_volume": 1,
        "nonpositive_price": 1,
        "ohlc_outside_range": 1,
        "timestamp_not_strictly_increasing": 1,
    }
    assert set(report["by_family"]) == {"equity"}

    # Reuse P8-ZEROVOL-ACCEPT's two counterexamples across direct store consumers.
    consumers = {}
    for name, filename in (
        ("candle_csv_validation", "candle_csv_validation.py"),
        ("monitor_candle_store_quality", "monitor-candle-store-quality.py"),
    ):
        spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
        assert spec and spec.loader
        consumer = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = consumer
        spec.loader.exec_module(consumer)
        consumers[name] = consumer
    validator = consumers["candle_csv_validation"]
    monitor = consumers["monitor_candle_store_quality"]
    zero_store = tmp_path / "zerovol"
    zero_path = zero_store / "equity/krx/D/0000Y0.csv"
    zero_path.parent.mkdir(parents=True)
    ts = int(datetime(2026, 10, 16, tzinfo=timezone.utc).timestamp())
    for volume in (0, 1):
        raw = f"{ts},102235,102235,102235,102250,{volume}"
        zero_path.write_text(raw + "\n", encoding="utf-8")
        scanned = module.scan(zero_store, 20, workers=1)
        assert scanned["scanned_files"] == 1
        assert scanned["anomaly_rows"] == volume
        assert scanned["by_reason"] == ({"ohlc_outside_range": 1} if volume else {})
        quality = monitor.scan(zero_store / "equity")
        assert quality["counts"]["rows"] == 1
        assert quality["status"] == ("review" if volume else "healthy")
        assert quality["counts"].get("date_bar_ohlc_envelope_candidate", 0) == volume
        if volume:
            with pytest.raises(validator.LocalStoreDataError) as rejected:
                validator.parse_candle_row(
                    raw, origin="local_store", error_type=validator.LocalStoreDataError
                )
            assert rejected.value.detail == "close_outside_low_high"
        else:
            accepted = validator.parse_candle_row(
                raw, origin="local_store", error_type=validator.LocalStoreDataError
            )
            assert accepted.values == (ts, 102235, 102235, 102235, 102250, 0)
            assert accepted.raw == raw
    contract = json.loads(
        (ROOT / "apps/open-trading-api/contracts/historical-candle-contract.json").read_text()
    )
    assert "volume_positive_implies_low_le_open_and_close_le_high" in contract["row"]["integrity"]


def test_scanner_exclusions_are_narrow_and_quarantine_requires_a_reason(tmp_path: Path):
    module = _module()
    flow = tmp_path / "investor-flow/krx/005930.csv"
    flow.parent.mkdir(parents=True)
    flow.write_text("not,ohlcv\n", encoding="utf-8")
    quarantine = tmp_path / "equity/_quarantine/rejected.csv"
    quarantine.parent.mkdir(parents=True)
    quarantine.write_text("broken\n", encoding="utf-8")
    report = module.scan(tmp_path, 20)
    assert report["scanned_files"] == 0
    assert report["excluded_files"] == 2
    assert report["quarantine_approval_errors"]
    (quarantine.parent / "reason.json").write_text(
        '{"reason":"approved_test_fixture","owner":"test"}', encoding="utf-8"
    )
    assert module.scan(tmp_path, 20)["quarantine_approval_errors"] == []


def test_scanner_reports_daily_stamps_duplicate_period_buckets_and_empty_inventory(
    tmp_path: Path,
):
    module = _module()
    daily = tmp_path / "equity/krx/D/BADSTAMP.csv"
    weekly = tmp_path / "equity/krx/W/DUP.csv"
    empty = tmp_path / "equity/nxt/D/EMPTY.csv"
    for path in (daily, weekly, empty):
        path.parent.mkdir(parents=True, exist_ok=True)
    daily.write_text("86401,10,12,9,11,1\n", encoding="utf-8")
    # 2026-08-31 and 2026-09-04 are the same ISO week.
    weekly.write_text(
        "1788134400,10,12,9,11,1\n1788480000,10,12,9,11,1\n",
        encoding="utf-8",
    )
    empty.write_text("", encoding="utf-8")

    report = module.scan(tmp_path, 20, workers=1)
    assert report["by_reason"] == {
        "daily_stamp_not_utc_midnight": 1,
        "duplicate_bucket": 1,
    }
    assert report["empty_file_count"] == 1
    assert report["empty_inventory"] == {"equity/nxt/D": 1}
    assert report["classifications"]["confirmed_invalid"]["count"] == 2
    assert report["snapshot"]["unstable_files"] == []


def test_bucket_duplicate_repair_keeps_latest_label_and_records_hash_coordinates(tmp_path: Path):
    scanner = _module()
    repair = _bucket_repair_module()
    monthly = tmp_path / "equity/krx/M/005930.csv"
    monthly.parent.mkdir(parents=True)
    monthly.write_text(
        "1782345600,10,12,9,11,1\n"
        "1782777600,20,22,19,21,2\n"
        "1785456000,30,32,29,31,3\n",
        encoding="utf-8",
    )
    before = scanner.scan(tmp_path, 20, workers=1)
    assert before["by_reason"] == {"duplicate_bucket": 1}
    scan_report = tmp_path / "scan.json"
    scan_report.write_text(json.dumps(before), encoding="utf-8")
    args = type(
        "Args",
        (),
        {
            "root": tmp_path,
            "scan_report": scan_report,
            "report": tmp_path / "repair.json",
            "apply": True,
        },
    )()
    result = repair.repair(args)
    assert result["files_changed"] == 1
    assert result["rejected_rows"] == 1
    assert monthly.read_text(encoding="utf-8").splitlines() == [
        "1782777600,20,22,19,21,2",
        "1785456000,30,32,29,31,3",
    ]
    reason = json.loads(
        (tmp_path / "_quarantine/n0-bucket-duplicates-20260904/reason.json").read_text(
            encoding="utf-8"
        )
    )
    assert reason["files"][0]["before_sha256"]
    rejected = (
        tmp_path
        / "_quarantine/n0-bucket-duplicates-20260904/equity/krx/M/005930.csv.rejected.tsv"
    ).read_text(encoding="utf-8")
    assert "2026-06\t1782345600\t1782777600" in rejected
    assert scanner.scan(tmp_path, 20, workers=1)["anomaly_rows"] == 0


def test_scanner_nxt_raw_audit_keeps_verdict_classes_separate(tmp_path: Path):
    module = _module()
    nxt = tmp_path / "store/equity/nxt/D"
    krx = tmp_path / "store/equity/krx/D"
    raw = tmp_path / "archive/raw"
    for path in (nxt, krx, raw):
        path.mkdir(parents=True)
    day1, day2 = 1777507200, 1777593600  # 2026-04-30 / 2026-05-01 UTC
    (raw / "bt_20260430.json").write_text(
        json.dumps(
            {
                "brdinfoTimeList": [
                    {
                        "isuSrdCd": "A005930",
                        "oppr": 10,
                        "hgpr": 12,
                        "lwpr": 9,
                        "curPrc": 11,
                        "accTdQty": 100,
                    },
                    {
                        "isuSrdCd": "A000660",
                        "oppr": 20,
                        "hgpr": 22,
                        "lwpr": 19,
                        "curPrc": 21,
                        "accTdQty": 100,
                    },
                ]
            }
        ),
        encoding="utf-8",
    )
    (raw / "bt_20260501.json").write_text(
        json.dumps(
            {
                "brdinfoTimeList": [
                    {"isuSrdCd": "A005930", "accTdQty": 0},
                    {"isuSrdCd": "A000660", "accTdQty": 0},
                ]
            }
        ),
        encoding="utf-8",
    )
    # 005930 positive-volume day is missing; its zero-volume day is expected empty.
    (nxt / "005930.csv").write_text("", encoding="utf-8")
    # 000660 exists but differs from raw. 999999 is absent from the raw ledger (ghost candidate).
    (nxt / "000660.csv").write_text(
        f"{day1},20,22,19,20,100\n", encoding="utf-8"
    )
    (nxt / "999999.csv").write_text(
        f"{day2},1,1,1,1,1\n", encoding="utf-8"
    )

    report = module.scan(
        tmp_path / "store",
        20,
        workers=1,
        nxt_archive_root=tmp_path / "archive",
    )
    counts = report["nxt_ledger_audit"]["counts"]
    assert counts["raw_trade_missing_in_store"] == 1
    assert counts["raw_expected_empty_no_trade"] == 2
    assert counts["raw_store_value_mismatch"] == 1
    assert counts["raw_ledger_ghost_candidate"] == 1
    assert report["classifications"]["confirmed_invalid"]["count"] == 0
    assert report["classifications"]["missing_retryable"]["count"] == 1
    assert report["classifications"]["expected_empty/no_trade"]["count"] == 2
    assert report["classifications"]["suspect"]["count"] == 2


def test_snapshot_gate_rechecks_a_file_when_initial_metadata_changed(tmp_path: Path):
    module = _module()
    path = tmp_path / "equity/krx/D/005930.csv"
    path.parent.mkdir(parents=True)
    path.write_text("86400,10,12,9,11,1\n", encoding="utf-8")
    task = (str(path), "equity/krx/D/005930.csv", 10)
    first = module._scan_file(task)
    results, changes, unstable = module._stable_results(
        tmp_path,
        [task],
        [first],
        {"equity/krx/D/005930.csv": {"inode": 0, "size": 0, "mtime_ns": 0}},
        2,
    )
    assert results[0]["rows"] == 1
    assert len(changes) == 1 and changes[0]["stable"] is True
    assert changes[0]["sha256_stable_read"]
    assert unstable == []


def test_validate_all_invokes_repo_wide_scanner() -> None:
    validate = (ROOT / "scripts/validate-all.sh").read_text(encoding="utf-8")
    assert "scan-candle-integrity.py" in validate
    assert '"${ROOT}/data/candle-store"' in validate


def test_repair_uses_paired_venue_and_checked_g3204_without_price_coercion(tmp_path: Path):
    scanner = _module()
    repair = _repair_module()
    krx = tmp_path / "equity/krx/D/005930.csv"
    nxt = tmp_path / "equity/nxt/D/005930.csv"
    us = tmp_path / "equity/us/D/BAD.csv"
    for path in (krx, nxt, us):
        path.parent.mkdir(parents=True, exist_ok=True)
    krx.write_text("86400,-10,12,9,11,0\n172800,11,13,10,12,1\n", encoding="utf-8")
    nxt.write_text("86400,10,12,9,11,0\n172800,11,13,10,12,1\n", encoding="utf-8")
    us.write_text("86400,20,19,18,19,1\n172800,21,22,20,21,1\n", encoding="utf-8")
    before = scanner.scan(tmp_path, 20, workers=1)
    scan_report = tmp_path / "before.json"
    scan_report.write_text(json.dumps(before), encoding="utf-8")
    requery = tmp_path / "requery"
    requery.mkdir()
    (requery / "BAD.json").write_text(
        json.dumps(
            {
                "source": "ls:g3204",
                "symbol": "BAD",
                "exchcd": "82",
                "pages": 1,
                "end_signal": "tr_cont_n",
                "rows": [
                    {"ts": 86400, "open": 18, "high": 19, "low": 17, "close": 19, "volume": 0},
                    {"ts": 172800, "open": 21, "high": 22, "low": 20, "close": 21, "volume": 1},
                ],
            }
        ),
        encoding="utf-8",
    )
    args = type(
        "Args",
        (),
        {
            "root": tmp_path,
            "requery_dir": requery,
            "scan_report": scan_report,
            "report": tmp_path / "repair.json",
            "restore_quarantine": None,
            "apply": True,
            "families": "equity,index,derivatives,bonds",
            "require_us_requery": True,
        },
    )()
    result = repair.repair(args)
    assert result["dispositions"] == {
        "replace_from_ls_g3204": 1,
        "replace_from_paired_venue": 1,
    }
    assert scanner.scan(tmp_path, 20, workers=1)["anomaly_rows"] == 0
    assert krx.read_text(encoding="utf-8").splitlines()[0] == "86400,10,12,9,11,0"
    assert us.read_text(encoding="utf-8").splitlines()[0] == "86400,18,19,17,19,0"
    assert repair._requery_path(requery, Path("equity/us/W/BAD.csv")) is None


def test_repair_restores_only_rejected_timestamps_fixed_by_requery(tmp_path: Path):
    repair = _repair_module()
    canonical = tmp_path / "equity/krx/D/023410.csv"
    canonical.parent.mkdir(parents=True)
    canonical.write_text("172800,20,22,19,21,1\n", encoding="utf-8")
    quarantine = tmp_path / "_quarantine/e-dq"
    rejected = quarantine / "equity/krx/D/023410.csv.rejected.tsv"
    rejected.parent.mkdir(parents=True)
    rejected.write_text(
        "line\treason\ttimestamp\tdisposition\trow\n"
        "1\tnonpositive_price\t86400\tquarantine_and_cut\t86400,-10,-10,-10,-10,0\n",
        encoding="utf-8",
    )
    requery = tmp_path / "requery/equity/krx/D"
    requery.mkdir(parents=True)
    (requery / "023410.json").write_text(
        json.dumps(
            {
                "source": "ls:t8451",
                "symbol": "023410",
                "rows": [
                    {"ts": 86400, "open": 10, "high": 12, "low": 9, "close": 11, "volume": 0},
                    {"ts": 172800, "open": 99, "high": 100, "low": 98, "close": 99, "volume": 1},
                ],
            }
        ),
        encoding="utf-8",
    )
    args = type(
        "Args",
        (),
        {
            "root": tmp_path,
            "requery_dir": tmp_path / "requery",
            "scan_report": None,
            "report": tmp_path / "restore.json",
            "restore_quarantine": quarantine,
            "apply": True,
            "families": "equity,index,derivatives,bonds",
            "require_us_requery": False,
        },
    )()
    result = repair.repair(args)
    assert result["restored_rows"] == 1
    assert canonical.read_text(encoding="utf-8").splitlines() == [
        "86400,10,12,9,11,0",
        "172800,20,22,19,21,1",
    ]


def test_repair_records_reason_for_preexisting_investor_flow_quarantine(tmp_path: Path):
    repair = _repair_module()
    quarantine = tmp_path / "investor-flow/_quarantine"
    quarantine.mkdir(parents=True)
    (quarantine / "008500-postdelist.csv").write_text("legacy\n", encoding="utf-8")
    args = type(
        "Args",
        (),
        {
            "root": tmp_path,
            "requery_dir": None,
            "scan_report": None,
            "report": tmp_path / "repair.json",
            "restore_quarantine": None,
            "apply": True,
            "families": "equity,index,derivatives,bonds",
            "require_us_requery": False,
        },
    )()
    repair.repair(args)
    reason = json.loads(
        (quarantine / "008500-postdelist-reason.json").read_text(encoding="utf-8")
    )
    assert reason["owner"] == "e-dq-20260902"
    assert reason["canonical_reason_record"].endswith("008500-postdelist-manifest.json")
