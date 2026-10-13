"""Executable contract for the N1 B-2 ledger-only missing-map projection."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/build-n1-missing-map.py"


def _write(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value), encoding="utf-8")


def _date(state: str, proof: str = "kr-open") -> dict[str, object]:
    return {
        "trading_date": "20260903",
        "state": state,
        "expected": True,
        "attempt_count": 1,
        "next_retry_at": None,
        "last_error_class": "coverage_unattainable" if state == "terminal" else None,
        "proof_id": f"proof-{state}",
        "request_hash": f"request-{state}",
        "calendar_proof_id": proof,
        "observed_rows": 1 if state != "retry" else 0,
        "observed_rows_hash": f"rows-{state}",
        "proof_kind": "non_resumable_request_failure"
        if state == "terminal"
        else "fixture",
    }


def test_missing_map_is_deterministic_and_keeps_terminal_out_of_recollection(
    tmp_path: Path,
):
    series = tmp_path / "series.json"
    market = tmp_path / "market.json"
    roster = tmp_path / "roster.json"
    master = tmp_path / "master.json"
    n0 = tmp_path / "n0.md"
    daily = tmp_path / "D"
    output = tmp_path / "missing.jsonl"
    manifest = tmp_path / "manifest.json"
    daily.mkdir()
    n0.write_text("inherited N0 baseline\n", encoding="utf-8")

    _write(
        market,
        {
            "schema_version": 2,
            "generated_at": "2026-09-04T00:00:00Z",
            "entries": [
                {
                    "market": "kr",
                    "venue": "krx",
                    "date": "20260903",
                    "state": "confirmed_open",
                    "proof": {"proof_id": "kr-open"},
                },
                {
                    "market": "kr",
                    "venue": "nxt",
                    "date": "20260903",
                    "state": "confirmed_open",
                    "proof": {"proof_id": "nxt-open-different-proof"},
                },
            ],
        },
    )
    eligibility = {
        "listing_start_date": "20260903",
        "listing_start_proof": "fixture",
        "listing_end_date": None,
        "listing_end_proof": "fixture",
        "eligibility_start_date": "20260903",
        "eligibility_start_proof": "fixture",
        "eligibility_end_date": None,
        "eligibility_end_proof": "fixture",
    }
    _write(
        series,
        {
            "schema_version": 1,
            "reconciled_at": "2026-09-04T00:01:00Z",
            "window_start": "20260805",
            "window_end": "20260904",
            "scan_complete": True,
            "stats": {"files_discovered": 4},
            "series": [
                {
                    "asset": "equity_kr",
                    "market": "kr",
                    "venue": "krx",
                    "symbol": f"00000{index}",
                    "timeframe": "D",
                    "eligibility": eligibility,
                    "store_ref": f"fixture/{index}.csv",
                    "dates": [_date(state)],
                }
                for index, state in enumerate(
                    ("complete", "partial", "retry", "terminal"), 1
                )
            ],
        },
    )
    _write(
        roster,
        {
            "covers_to": "20260903",
            "codes": {
                "000001": {"last": "20260903"},
                "000002": {"last": "20260902"},
            },
        },
    )
    _write(master, [{"code": code} for code in ("000001", "000002", "000003")])
    for code in ("000001", "000002", "000003", "999999"):
        (daily / f"{code}.csv").touch()

    command = [
        sys.executable,
        str(SCRIPT),
        "--series-ledger",
        str(series),
        "--market-ledger",
        str(market),
        "--n0-report",
        str(n0),
        "--nxt-roster",
        str(roster),
        "--kr-master",
        str(master),
        "--nxt-d-dir",
        str(daily),
        "--output",
        str(output),
        "--manifest",
        str(manifest),
        "--baseline-head",
        "93a6f8b1",
    ]
    subprocess.run(command, check=True, capture_output=True, text=True)
    first_output = output.read_bytes()
    first_manifest = manifest.read_bytes()
    subprocess.run(command, check=True, capture_output=True, text=True)

    assert output.read_bytes() == first_output
    assert manifest.read_bytes() == first_manifest
    rows = [
        json.loads(line) for line in output.read_text(encoding="utf-8").splitlines()
    ]
    summary = json.loads(manifest.read_text(encoding="utf-8"))
    assert [row["state"] for row in rows] == ["partial", "retry", "terminal"]
    assert [row["disposition"] for row in rows] == [
        "recollect_candidate",
        "recollect_candidate",
        "terminal_evidence_only",
    ]
    assert summary["counts"]["recollectable_coordinates"] == 2
    assert summary["counts"]["by_state"]["complete"]["coordinates"] == 1
    assert summary["artifact"]["sha256"] == hashlib.sha256(first_output).hexdigest()
    assert summary["baseline"]["full_rescan_performed"] is False
    assert summary["nxt_empty_daily_stasis"]["empty_classification"] == {
        "current_roster_and_master": 1,
        "former_roster_and_current_master": 1,
        "never_roster_and_current_master": 1,
        "not_in_current_master": 1,
    }

    # Matching empty IDs must never count as a bound calendar proof.
    market_document = json.loads(market.read_text(encoding="utf-8"))
    series_document = json.loads(series.read_text(encoding="utf-8"))
    for proof in ("", "unavailable:derivative_overseas_calendar_axis_not_defined"):
        market_document["entries"][0]["proof"]["proof_id"] = proof
        _write(market, market_document)
        series_document["series"][0]["dates"][0]["calendar_proof_id"] = proof
        _write(series, series_document)
        rejected = subprocess.run(command, check=False, capture_output=True, text=True)
        assert rejected.returncode != 0
        assert "confirmed-open market calendar proof is empty" in rejected.stderr
        assert output.read_bytes() == first_output
        assert manifest.read_bytes() == first_manifest
