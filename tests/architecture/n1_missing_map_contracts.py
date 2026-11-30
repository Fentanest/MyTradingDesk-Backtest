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

    # Current collection policy omits known non-target and trash coordinates,
    # while the historical ledger itself remains unchanged.
    targets = tmp_path / "shared/collection-targets/kr.json"
    target_document = {"version": 1, "mode": "list", "updated_at": "2026-10-23T00:00:00Z", "symbols": [{"code": code, "added_at": "2026-10-23T00:00:00Z"} for code in ("000001", "000002", "000003", "000004", "000006")]}
    _write(targets, target_document)
    catalog_path = tmp_path / "shared/catalog/kr/symbols.json"
    catalog_document = [{"code": f"00000{i}", "name": f"fixture {i}", "market": "KOSPI"} for i in range(1, 7)]
    _write(catalog_path, catalog_document)
    _write(tmp_path / "shared/candle-trash/kr-000006.json", {"market": "kr", "symbol": "000006", "state": "trashed"})
    document = json.loads(series.read_text())
    for code in ("000005", "000006"):
        document["series"].append({**document["series"][2], "symbol": code, "store_ref": f"fixture/{code}.csv"})
    _write(series, document)
    ledger_before = series.read_bytes()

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

    assert series.read_bytes() == ledger_before
    assert not {"000005", "000006"} & {row["symbol"] for row in rows}
    targets.write_text("{")
    unknown = subprocess.run(command, check=False, capture_output=True, text=True)
    assert unknown.returncode != 0
    assert output.read_bytes() == first_output
    assert manifest.read_bytes() == first_manifest
    _write(targets, {"mode": "list", "symbols": []})
    incomplete = subprocess.run(command, check=False, capture_output=True, text=True)
    assert incomplete.returncode != 0
    assert output.read_bytes() == first_output
    assert manifest.read_bytes() == first_manifest
    _write(targets, target_document)
    _write(catalog_path, [{"code": "000001"}])
    incomplete_catalog = subprocess.run(command, check=False, capture_output=True, text=True)
    assert incomplete_catalog.returncode != 0
    assert output.read_bytes() == first_output
    assert manifest.read_bytes() == first_manifest
    _write(catalog_path, catalog_document)

    # Calendar proof never locks planning: same coordinates, only diagnostics change.
    baseline_rows = rows
    market_document = json.loads(market.read_text(encoding="utf-8"))
    series_document = json.loads(series.read_text(encoding="utf-8"))
    assert {row["calendar_diagnostic"]["status"] for row in baseline_rows} == {"bound"}
    for proof in ("", "unavailable:derivative_overseas_calendar_axis_not_defined"):
        market_document["entries"][0]["proof"]["proof_id"] = proof
        _write(market, market_document)
        series_document["series"][0]["dates"][0]["calendar_proof_id"] = proof
        _write(series, series_document)
        subprocess.run(command, check=True, capture_output=True, text=True)
        relaxed = [json.loads(line) for line in output.read_text(encoding="utf-8").splitlines()]
        assert [(r["symbol"], r["state"]) for r in relaxed] == [(r["symbol"], r["state"]) for r in baseline_rows]
        assert {r["calendar_diagnostic"]["status"] for r in relaxed} == {"unavailable"}
    # Mismatched proof and absent entry.
    market_document["entries"][0]["proof"]["proof_id"] = "other"
    series_document["series"][0]["dates"][0]["calendar_proof_id"] = "kr-open"
    _write(market, market_document)
    _write(series, series_document)
    subprocess.run(command, check=True, capture_output=True, text=True)
    summary = json.loads(manifest.read_text(encoding="utf-8"))
    assert summary["calendar_diagnostics"]["by_status"] == {"mismatch": 4}
    market_document["entries"] = []
    _write(market, market_document)
    subprocess.run(command, check=True, capture_output=True, text=True)
    summary = json.loads(manifest.read_text(encoding="utf-8"))
    assert summary["calendar_diagnostics"]["by_status"] == {"missing": 4}
    # Unreadable market ledger: reason preserved, plan still produced.
    market.write_text("{", encoding="utf-8")
    subprocess.run(command, check=True, capture_output=True, text=True)
    summary = json.loads(manifest.read_text(encoding="utf-8"))
    rows = [json.loads(line) for line in output.read_text(encoding="utf-8").splitlines()]
    assert [row["state"] for row in rows] == ["partial", "retry", "terminal"]
    assert summary["calendar_diagnostics"]["by_status"] == {"ledger_read_error": 4}
    assert summary["calendar_diagnostics"]["market_ledger_read_error"]
    assert rows[0]["calendar_diagnostic"]["reason"] == summary["calendar_diagnostics"]["market_ledger_read_error"]
    market.unlink()
    subprocess.run(command, check=True, capture_output=True, text=True)
    assert json.loads(manifest.read_text(encoding="utf-8"))["calendar_diagnostics"]["by_status"] == {"ledger_read_error": 4}

    # Real integrity errors still reject.
    good_series = json.loads(json.dumps(series_document))
    broken = json.loads(json.dumps(good_series))
    broken["series"][0]["dates"][0]["state"] = "bogus"
    _write(series, broken)
    assert subprocess.run(command, check=False, capture_output=True, text=True).returncode != 0
    duplicate = json.loads(json.dumps(good_series))
    duplicate["series"][1]["dates"].append(dict(duplicate["series"][1]["dates"][0]))
    _write(series, duplicate)
    assert subprocess.run(command, check=False, capture_output=True, text=True).returncode != 0
    series.write_text("{", encoding="utf-8")
    assert subprocess.run(command, check=False, capture_output=True, text=True).returncode != 0

    # expected=false rows with real received data keep their date, labelled by basis.
    observed = json.loads(json.dumps(good_series))
    observed["series"][1]["dates"].append(
        {**_date("partial"), "trading_date": "20260904", "expected": False}
    )
    observed["series"][1]["dates"].append(
        {**_date("partial"), "trading_date": "20260905", "expected": False, "observed_rows": 0}
    )
    observed["series"].append({**observed["series"][1], "symbol": "000001", "dates": []})
    _write(series, observed)
    _write(market, {"schema_version": 2, "entries": []})
    subprocess.run(command, check=True, capture_output=True, text=True)
    rows = [json.loads(line) for line in output.read_text(encoding="utf-8").splitlines()]
    by_date = {(r["symbol"], r["trading_date"]): r["date_basis"] for r in rows}
    assert by_date[("000002", "20260903")] == "legacy_expected"
    assert by_date[("000002", "20260904")] == "observed_received"
    assert ("000002", "20260905") not in by_date
    summary = json.loads(manifest.read_text(encoding="utf-8"))
    assert summary["date_basis"]["observed_received"] == 1
    assert summary["unknown_date_ranges"]["series_without_date_input"] == 1
