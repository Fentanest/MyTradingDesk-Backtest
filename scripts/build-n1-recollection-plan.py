#!/usr/bin/env python3
"""Build the bounded N1 recollection plan from the canonical B-2 map.

Conclusion: a missing coordinate is not itself a provider call. This projection
groups dates by physical series, gives terminal evidence precedence over retry,
and separates the F-owned US daily prefilter and every non-LS provider before
any request can enter E-CTL.

Rejected alternatives: importing every ``partial|retry`` row would retry
terminal series, violate the KIS allowlist, duplicate F ownership, and create a
request per trading date. The checked JSONL plan retains every owner disposition
but marks only ``b_ls_recollection`` records dispatchable.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import tempfile
from collections import Counter
from collections.abc import Iterable
from pathlib import Path
from typing import Any

RECOLLECTABLE_STATES = frozenset({"partial", "retry"})
MISSING_STATES = frozenset({*RECOLLECTABLE_STATES, "terminal"})
PROVIDERS = {
    "equity_kr": "kis:FHKST03010100,FHKST03010230",
    "equity_us": "ls:g3204,g3203",
    # 현행 원천표(2026-10-22): 국장=한투, 미장=LS. 아래 값은 코어 candle_ingestion.rs provider_for 와 같다.
    # bond_yield_indicator: P1(2026-10-22) 뒤 코어 provider_for 는 이 자산을
    # BOND_YIELD_PROVIDER_UNAVAILABLE 로 거부한다(토스 원천 제거). 여기서도 원천을
    # 명시적 "unavailable" 로 두고 _owner 가 blocked(발송 불가)로 분류한다.
    "index_kr": "kis:FHKUP03500100,FHKUP03500200",
    "index_us": "ls:t3518",
    "derivative_kr": "ls:t9943,t8465,t8466",
    "derivative_overseas": "ls:o3103,o3108",
    "bond_security": "kis:FHKBJ773701C0",
    "bond_yield_indicator": "unavailable:bond_yield_indicator",
}


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--missing-map", type=Path, required=True)
    parser.add_argument("--missing-map-manifest", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--baseline-head", required=True)
    parser.add_argument("--output-ref")
    return parser


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def _canonical_line(value: Any) -> bytes:
    return (
        json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        + "\n"
    ).encode()


def _write_atomic(path: Path, chunks: Iterable[bytes]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    temporary = Path(temporary_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            for chunk in chunks:
                handle.write(chunk)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
        directory_fd = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    finally:
        temporary.unlink(missing_ok=True)


def _request_market(asset: str, market: str, venue: str) -> str:
    if asset == "equity_kr":
        return venue
    if asset in {"index_kr", "derivative_kr"}:
        return "krx"
    return market


def _owner(asset: str, timeframe: str, provider: str, has_terminal: bool) -> str:
    if has_terminal:
        return "terminal_evidence_only"
    if asset == "equity_us" and timeframe == "D":
        return "f_us_daily_prefilter"
    if not provider.startswith("ls:") and not (
        asset in {"equity_kr", "index_kr"} and provider == PROVIDERS[asset]
    ):
        return "blocked_non_ls_provider"
    return "b_ls_recollection"


def _build(args: argparse.Namespace) -> dict[str, Any]:
    if args.output.resolve() == args.manifest.resolve():
        raise ValueError("output and manifest paths must differ")
    source_manifest = json.loads(args.missing_map_manifest.read_text(encoding="utf-8"))
    if source_manifest.get("kind") != "n1_series_date_missing_map":
        raise ValueError("source manifest is not the N1 B-2 missing map")
    source_hash = _sha256(args.missing_map)
    if source_manifest.get("artifact", {}).get("sha256") != source_hash:
        raise ValueError("B-2 missing-map SHA-256 does not match its manifest")

    series: dict[tuple[str, ...], dict[str, Any]] = {}
    coordinates = 0
    calendar_reasons: Counter[str] = Counter()
    with args.missing_map.open(encoding="utf-8") as handle:
        for line_number, raw_line in enumerate(handle, 1):
            record = json.loads(raw_line)
            state = str(record.get("state", ""))
            if state not in MISSING_STATES:
                raise ValueError(f"unexpected state on map line {line_number}: {state}")
            key = tuple(
                str(record[field])
                for field in ("asset", "market", "venue", "symbol", "timeframe")
            )
            bucket = series.setdefault(
                key,
                {
                    "dates": set(),
                    "states": Counter(),
                    "observed_rows": 0,
                    "calendar_proof_ids": set(),
                    "calendar_status": Counter(),
                    "date_basis": Counter(),
                },
            )
            date = str(record["trading_date"])
            if len(date) != 8 or not date.isascii() or not date.isdigit():
                raise ValueError(
                    f"invalid trading date on map line {line_number}: {date}"
                )
            if date in bucket["dates"]:
                raise ValueError(
                    f"duplicate series date on map line {line_number}: {key}/{date}"
                )
            bucket["dates"].add(date)
            bucket["states"][state] += 1
            bucket["observed_rows"] += int(record.get("observed_rows", 0))
            # The calendar never gates planning (2026-11-09 user decision):
            # only usable proofs are listed, every other case is a diagnostic.
            calendar_proof_id = str(record.get("calendar_proof_id", ""))
            diagnostic = record.get("calendar_diagnostic")
            if isinstance(diagnostic, dict):
                status = str(diagnostic.get("status", "unknown"))
                reason = str(diagnostic.get("reason", ""))
            elif calendar_proof_id.strip() and not calendar_proof_id.startswith("unavailable:"):
                status, reason = "bound", ""
            else:
                status, reason = "unavailable", "calendar proof id empty or unavailable"
            bucket["calendar_status"][status] += 1
            if status != "bound":
                calendar_reasons[f"{status}: {reason}"] += 1
            elif calendar_proof_id.strip():
                bucket["calendar_proof_ids"].add(calendar_proof_id)
            bucket["date_basis"][str(record.get("date_basis", "legacy_expected"))] += 1
            coordinates += 1

    records: list[dict[str, Any]] = []
    owner_series: Counter[str] = Counter()
    owner_coordinates: Counter[str] = Counter()
    owner_recollectable_coordinates: Counter[str] = Counter()
    owner_page_floors: Counter[str] = Counter()
    state_counts: Counter[str] = Counter()
    terminal_suppressed = 0
    calendar_status_total: Counter[str] = Counter()
    for key in sorted(series):
        asset, market, venue, symbol, timeframe = key
        bucket = series[key]
        provider = PROVIDERS.get(asset)
        if provider is None:
            raise ValueError(f"unknown asset provider ownership: {asset}")
        states = bucket["states"]
        has_terminal = states["terminal"] > 0
        owner = _owner(asset, timeframe, provider, has_terminal)
        recollectable_coordinates = sum(states[state] for state in RECOLLECTABLE_STATES)
        if has_terminal:
            terminal_suppressed += recollectable_coordinates
        dates = sorted(bucket["dates"])
        page_floor = (
            max(1, math.ceil(bucket["observed_rows"] / 500))
            if recollectable_coordinates
            else 0
        )
        record = {
            "schema_version": 1,
            "asset": asset,
            "ledger_market": market,
            "venue": venue,
            "request_market": _request_market(asset, market, venue),
            "symbol": symbol,
            "timeframe": timeframe,
            "provider": provider,
            "owner": owner,
            "dispatchable": owner == "b_ls_recollection",
            "required_start_date": dates[0],
            "required_end_date": dates[-1],
            "missing_coordinates": len(dates),
            "recollectable_coordinates": recollectable_coordinates,
            "state_counts": {state: states[state] for state in sorted(states)},
            "observed_rows": bucket["observed_rows"],
            "observed_page_lower_bound": page_floor,
            "calendar_proof_ids": sorted(bucket["calendar_proof_ids"]),
            "calendar_diagnostics": dict(sorted(bucket["calendar_status"].items())),
            "date_basis": dict(sorted(bucket["date_basis"].items())),
            "missing_map_sha256": source_hash,
        }
        record["series_plan_id"] = hashlib.sha256(_canonical_line(record)).hexdigest()
        records.append(record)
        owner_series[owner] += 1
        owner_coordinates[owner] += len(dates)
        owner_recollectable_coordinates[owner] += recollectable_coordinates
        owner_page_floors[owner] += page_floor
        state_counts.update(states)
        calendar_status_total.update(bucket["calendar_status"])

    _write_atomic(args.output, (_canonical_line(record) for record in records))
    manifest = {
        "schema_version": 1,
        "kind": "n1_b_recollection_plan",
        "baseline_head": args.baseline_head,
        "source": {
            "missing_map": str(args.missing_map),
            "missing_map_sha256": source_hash,
            "missing_map_manifest": str(args.missing_map_manifest),
            "missing_map_manifest_sha256": _sha256(args.missing_map_manifest),
        },
        "contracts": {
            "one_record_per_series": True,
            "terminal_precedes_retry": True,
            "terminal_recollectable": False,
            "f_us_daily_prefilter_dispatchable_in_b": False,
            "non_ls_dispatchable_in_b": True,
            "allowed_provider_prefix": "ls:",
            "domestic_equity_provider": PROVIDERS["equity_kr"],
            "dispatch_window": "Asia/Seoul 04:00 <= local < 09:00",
            "observed_page_lower_bound_is_budget": False,
        },
        "counts": {
            "source_coordinates": coordinates,
            "series": len(records),
            "by_state": dict(sorted(state_counts.items())),
            "by_owner": {
                owner: {
                    "series": owner_series[owner],
                    "coordinates": owner_coordinates[owner],
                    "recollectable_coordinates": owner_recollectable_coordinates[owner],
                    "observed_page_lower_bound": owner_page_floors[owner],
                }
                for owner in sorted(owner_series)
            },
            "terminal_precedence_suppressed_recollectable_coordinates": terminal_suppressed,
            "calendar_diagnostics": {
                "by_status": dict(sorted(calendar_status_total.items())),
                "by_reason": dict(sorted(calendar_reasons.items())),
                "gates_planning": False,
            },
        },
        "artifact": {
            "ref": args.output_ref or str(args.output),
            "format": "canonical-jsonl-one-series-per-line",
            "sha256": _sha256(args.output),
            "lines": len(records),
        },
    }
    _write_atomic(args.manifest, [_canonical_line(manifest)])
    return manifest


def main() -> int:
    args = _parser().parse_args()
    print(json.dumps(_build(args), ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
