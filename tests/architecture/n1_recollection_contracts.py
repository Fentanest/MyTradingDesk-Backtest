"""Executable contracts for the N1 bounded, LS-only recollection path."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILD = ROOT / "scripts/build-n1-recollection-plan.py"
IMPORT = ROOT / "scripts/import-n1-recollection-plan.py"
RUST_QUEUE = ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs"
RUST_FETCH = (
    ROOT / "apps/open-trading-api/core-engine-rust/src/candle_ingestion_fetch.rs"
)
RUST_MAIN = ROOT / "apps/open-trading-api/core-engine-rust/src/main.rs"


def _canonical(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n"


def _row(
    asset: str,
    market: str,
    venue: str,
    symbol: str,
    timeframe: str,
    date: str,
    state: str,
    observed_rows: int = 0,
) -> dict[str, object]:
    return {
        "asset": asset,
        "market": market,
        "venue": venue,
        "symbol": symbol,
        "timeframe": timeframe,
        "trading_date": date,
        "state": state,
        "observed_rows": observed_rows,
        "calendar_proof_id": f"calendar-{market}-{date}",
    }


def test_recollection_plan_separates_terminal_f_and_non_ls_ownership(tmp_path: Path):
    missing = tmp_path / "missing.jsonl"
    source_manifest = tmp_path / "missing.manifest.json"
    plan = tmp_path / "plan.jsonl"
    plan_manifest = tmp_path / "plan.manifest.json"
    rows = [
        _row("equity_kr", "kr", "krx", "005930", "1m", "20260902", "partial", 390),
        _row("equity_kr", "kr", "krx", "005930", "1m", "20260903", "retry"),
        _row("equity_kr", "kr", "nxt", "000660", "1m", "20260902", "partial"),
        _row("equity_kr", "kr", "nxt", "000660", "1m", "20260903", "terminal"),
        _row("equity_us", "us", "regular", "AAPL", "D", "20260903", "retry"),
        _row("equity_us", "us", "regular", "MSFT", "W", "20260903", "retry"),
        _row("bond_security", "kr", "krx", "KR123", "D", "20260903", "retry"),
        _row("index_kr", "kr", "krx", "KS11", "D", "20260903", "retry"),
        _row("bond_yield_indicator", "kr", "krx", "KR_BOND_10Y", "D", "20260903", "retry"),
    ]
    missing.write_text("".join(_canonical(row) for row in rows), encoding="utf-8")
    missing_hash = hashlib.sha256(missing.read_bytes()).hexdigest()
    source_manifest.write_text(
        json.dumps(
            {
                "kind": "n1_series_date_missing_map",
                "artifact": {"sha256": missing_hash},
            }
        ),
        encoding="utf-8",
    )
    command = [
        sys.executable,
        str(BUILD),
        "--missing-map",
        str(missing),
        "--missing-map-manifest",
        str(source_manifest),
        "--output",
        str(plan),
        "--manifest",
        str(plan_manifest),
        "--baseline-head",
        "93a6f8b1",
    ]
    subprocess.run(command, check=True, capture_output=True, text=True)
    first_plan = plan.read_bytes()
    first_manifest = plan_manifest.read_bytes()
    subprocess.run(command, check=True, capture_output=True, text=True)
    assert plan.read_bytes() == first_plan
    assert plan_manifest.read_bytes() == first_manifest

    records = {
        (row["symbol"], row["timeframe"]): row
        for row in map(json.loads, plan.read_text(encoding="utf-8").splitlines())
    }
    assert records[("005930", "1m")]["owner"] == "b_ls_recollection"
    assert records[("005930", "1m")]["request_market"] == "krx"
    assert records[("005930", "1m")]["required_start_date"] == "20260902"
    assert records[("005930", "1m")]["required_end_date"] == "20260903"
    assert records[("000660", "1m")]["owner"] == "terminal_evidence_only"
    assert records[("000660", "1m")]["dispatchable"] is False
    assert records[("AAPL", "D")]["owner"] == "f_us_daily_prefilter"
    assert records[("MSFT", "W")]["owner"] == "b_ls_recollection"
    assert records[("KR123", "D")]["owner"] == "blocked_non_ls_provider"
    assert records[("KR_BOND_10Y", "D")]["owner"] == "blocked_non_ls_provider"
    assert records[("KR_BOND_10Y", "D")]["dispatchable"] is False
    # P1: 코어와 같이 채권 금리 원천은 명시적으로 없다(토스 제거).
    assert records[("KR_BOND_10Y", "D")]["provider"] == "unavailable:bond_yield_indicator"
    # 현행 원천표: 국장 지수도 한투(코어 provider_for 와 동일), 토스 행은 없다.
    assert records[("KS11", "D")]["provider"] == "kis:FHKUP03500100,FHKUP03500200"
    assert records[("KS11", "D")]["owner"] == "b_ls_recollection"

    manifest = json.loads(plan_manifest.read_text(encoding="utf-8"))
    assert (
        manifest["counts"]["terminal_precedence_suppressed_recollectable_coordinates"]
        == 1
    )
    assert manifest["counts"]["by_owner"]["b_ls_recollection"]["series"] == 3
    assert manifest["contracts"]["non_ls_dispatchable_in_b"] is True
    assert records[("005930", "1m")]["provider"] == "kis:FHKST03010100,FHKST03010230"

    dry_run = subprocess.run(
        [
            sys.executable,
            str(IMPORT),
            "--plan",
            str(plan),
            "--manifest",
            str(plan_manifest),
            "--limit",
            "10",
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    result = json.loads(dry_run.stdout)
    assert result["mode"] == "dry_run"
    assert result["selected"] == 3
    assert result["transport_started_by_import"] is False

    # A valid input hash alone cannot authorize a missing-map row with no proof.
    for proof in ("", "unavailable:derivative_overseas_calendar_axis_not_defined"):
        rows[0]["calendar_proof_id"] = proof
        missing.write_text("".join(_canonical(row) for row in rows), encoding="utf-8")
        source_manifest.write_text(
            json.dumps(
                {
                    "kind": "n1_series_date_missing_map",
                    "artifact": {"sha256": hashlib.sha256(missing.read_bytes()).hexdigest()},
                }
            ),
            encoding="utf-8",
        )
        rejected = subprocess.run(command, check=False, capture_output=True, text=True)
        assert rejected.returncode != 0
        assert "empty or unavailable calendar proof" in rejected.stderr
        assert plan.read_bytes() == first_plan
        assert plan_manifest.read_bytes() == first_manifest


def test_recollection_transport_is_internal_typed_and_night_bounded():
    queue = RUST_QUEUE.read_text(encoding="utf-8")
    fetch = RUST_FETCH.read_text(encoding="utf-8")
    main = RUST_MAIN.read_text(encoding="utf-8")

    assert '"/internal/candles/ingestion/integrity-recollection"' in main
    assert '"B recollection permits assigned candle providers only"' in queue
    assert '"US equity D belongs to the F daily-prefilter pipeline"' in queue
    assert 'request.request_source != "integrity_recollection"' in queue
    assert "(4..9).contains(&hour)" in queue
    assert "INTEGRITY_RECOLLECTION_MAX_ATTEMPTS: u32 = 3" in queue
    assert "confirmed_open_recollection_no_data" in queue
    assert '"integrity_recollection"' in queue
    assert "fetch_domestic_equity(state, request).await" in fetch
    assert "fetch_overseas_equity(state, request).await" in fetch
    for tr in ("t8451", "t8452"):
        assert f'"{tr}"' not in fetch
    assert "kis_pages::fetch_queue(state, request).await" in fetch
    for tr in ("g3203", "g3204"):
        assert f'"{tr}"' in fetch
    assert "RequestedRangeCovered" in fetch
    assert "oldest_provider_date" in fetch
    assert "coverage_unattainable" in fetch
