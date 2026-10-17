#!/usr/bin/env python3
"""Read-only persistent candle-store quality monitor (ROAD-DATA-2).

The monitor never repairs market data.  It scans the repository's canonical CSV
store, writes an atomic current snapshot and appends only changed alert sets to
an audit journal.  Lifecycle/corporate-action jumps are kept separate from
structural corruption so an operator cannot accidentally "repair" a split.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import os
import re
import tempfile
from collections import Counter
from datetime import UTC, datetime
from pathlib import Path
from typing import Any


def atomic_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, raw = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False, sort_keys=True, allow_nan=False)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(raw, path)
    finally:
        if os.path.exists(raw):
            os.unlink(raw)


def append_changed(path: Path, payload: dict[str, Any]) -> None:
    comparable = {key: value for key, value in payload.items() if key not in {"observed_at", "fingerprint"}}
    fingerprint = hashlib.sha256(
        json.dumps(comparable, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    payload["fingerprint"] = fingerprint
    previous = None
    if path.exists():
        try:
            previous = json.loads(path.read_text(encoding="utf-8").splitlines()[-1]).get("fingerprint")
        except (IndexError, json.JSONDecodeError, OSError):
            previous = None
    if previous == fingerprint:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(payload, ensure_ascii=False, sort_keys=True, allow_nan=False) + "\n")
        handle.flush()
        os.fsync(handle.fileno())


def parse_row(row: list[str]) -> tuple[int, float, float, float, float, float]:
    if len(row) not in (6, 10):
        raise ValueError("column_count")
    ts = int(row[0])
    values = tuple(float(value) for value in row[1:6])
    if not all(math.isfinite(value) for value in values):
        raise ValueError("non_finite")
    open_, high, low, close, volume = values
    return ts, open_, high, low, close, volume


def classify_counts(counts: Counter[str] | dict[str, int]) -> tuple[str, int, int]:
    structural = sum(
        counts.get(name, 0)
        for name in (
            "unreadable_files", "column_count", "parse_error", "non_finite",
            "negative_volume", "negative_price", "non_positive_price", "ohlc_envelope",
            "duplicate_timestamp", "non_monotonic_timestamp",
        )
    )
    # A market-data CSV contains trades, not guaranteed zero-volume rows for
    # every wall-clock bucket. An intraday hole is therefore a coverage
    # candidate that needs venue/lifecycle evidence, not structural corruption.
    coverage = counts.get("unexpected_intraday_gap", 0)
    review = coverage + sum(
        counts.get(name, 0)
        for name in (
            "lifecycle_jump_candidate",
            "date_bar_zero_price_candidate",
            "date_bar_ohlc_envelope_candidate",
        )
    )
    status = "unhealthy" if structural else "review" if review else "healthy"
    return status, structural, coverage


def scan(root: Path, sample_limit: int = 100) -> dict[str, Any]:
    counts: Counter[str] = Counter()
    samples: dict[str, list[dict[str, Any]]] = {}
    files = sorted(root.glob("*/*/*.csv"))
    for path in files:
        counts["files"] += 1
        previous_ts: int | None = None
        previous_close: float | None = None
        period_match = re.fullmatch(r"(\d+)m", path.parent.name)
        expected_seconds = int(period_match.group(1)) * 60 if period_match else None
        seen: set[int] = set()
        try:
            handle = path.open(encoding="utf-8", newline="")
        except OSError as exc:
            counts["unreadable_files"] += 1
            samples.setdefault("unreadable_files", []).append({"path": str(path), "error": type(exc).__name__})
            continue
        with handle:
            for line_number, row in enumerate(csv.reader(handle), start=1):
                counts["rows"] += 1
                try:
                    ts, open_, high, low, close, volume = parse_row(row)
                except (ValueError, OverflowError) as exc:
                    reason = str(exc) if str(exc) in {
                        "column_count", "non_finite"
                    } else "parse_error"
                    counts[reason] += 1
                    bucket = samples.setdefault(reason, [])
                    if len(bucket) < sample_limit:
                        bucket.append({"path": str(path), "line": line_number})
                    continue
                is_intraday = expected_seconds is not None
                if volume < 0:
                    reason = "negative_volume"
                elif min(open_, high, low, close) < 0:
                    # Prices cannot be negative on any bar horizon. Keep this
                    # structural even when the source is a derived date bar.
                    reason = "negative_price"
                elif min(open_, high, low, close) == 0:
                    # KRX date bars contain long-lived zero-price/no-trade and
                    # pre-listing placeholders. They need lifecycle/provider
                    # evidence, not an automatic corruption verdict. A minute
                    # bar has no such valid representation and remains a hard
                    # structural failure.
                    reason = (
                        "non_positive_price"
                        if is_intraday
                        else "date_bar_zero_price_candidate"
                    )
                elif volume > 0 and (high < max(open_, close, low) or low > min(open_, close, high)):
                    # Adjusted historical date bars can mix adjustment axes;
                    # keep those in the lifecycle review lane. Intraday OHLC
                    # with positive volume outside its envelope is structurally invalid.
                    reason = (
                        "ohlc_envelope"
                        if is_intraday
                        else "date_bar_ohlc_envelope_candidate"
                    )
                else:
                    reason = ""
                if reason:
                    counts[reason] += 1
                    bucket = samples.setdefault(reason, [])
                    if len(bucket) < sample_limit:
                        bucket.append({"path": str(path), "line": line_number, "ts": ts})
                    continue
                if ts in seen:
                    counts["duplicate_timestamp"] += 1
                    bucket = samples.setdefault("duplicate_timestamp", [])
                    if len(bucket) < sample_limit:
                        bucket.append({"path": str(path), "line": line_number, "ts": ts})
                if previous_ts is not None and ts <= previous_ts:
                    counts["non_monotonic_timestamp"] += 1
                    bucket = samples.setdefault("non_monotonic_timestamp", [])
                    if len(bucket) < sample_limit:
                        bucket.append({"path": str(path), "line": line_number, "ts": ts})
                if previous_ts is not None and expected_seconds is not None:
                    gap = ts - previous_ts
                    # Only diagnose intraday holes. Overnight/session boundaries
                    # are deliberately outside this monitor's authority; six
                    # hours is longer than any continuous KRX/NXT/US segment.
                    if expected_seconds < gap <= 6 * 3600:
                        counts["unexpected_intraday_gap"] += 1
                        bucket = samples.setdefault("unexpected_intraday_gap", [])
                        if len(bucket) < sample_limit:
                            bucket.append({
                                "path": str(path),
                                "line": line_number,
                                "previous_ts": previous_ts,
                                "ts": ts,
                                "missing_slots": max(0, gap // expected_seconds - 1),
                            })
                if previous_close is not None and previous_close > 0:
                    ratio = close / previous_close
                    if ratio < 0.5 or ratio > 2.0:
                        counts["lifecycle_jump_candidate"] += 1
                        bucket = samples.setdefault("lifecycle_jump_candidate", [])
                        if len(bucket) < sample_limit:
                            bucket.append({"path": str(path), "line": line_number, "ts": ts, "ratio": round(ratio, 6)})
                seen.add(ts)
                previous_ts = ts
                previous_close = close
    status, structural, coverage = classify_counts(counts)
    return {
        "schema_version": 1,
        "status": status,
        "scope": str(root),
        "observed_at": datetime.now(UTC).isoformat(),
        "counts": dict(sorted(counts.items())),
        "structural_alerts": structural,
        "coverage_gap_candidates": coverage,
        "coverage_candidates_are_not_automatic_corruption": True,
        "lifecycle_owner": "ROAD-DATA-1",
        "lifecycle_candidates_are_not_automatic_repairs": True,
        "samples": samples,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--store", type=Path, default=Path("data/candle-store/equity"))
    parser.add_argument("--output", type=Path, default=Path("data/diagnostics/operations/candle-quality-latest.json"))
    parser.add_argument("--journal", type=Path, default=Path("data/diagnostics/operations/candle-quality-alerts.jsonl"))
    parser.add_argument("--fail-on-alert", action="store_true")
    args = parser.parse_args()
    result = scan(args.store.resolve())
    append_changed(args.journal.resolve(), dict(result))
    atomic_json(args.output.resolve(), result)
    print(json.dumps({"status": result["status"], "counts": result["counts"]}, ensure_ascii=False))
    return 2 if args.fail_on_alert and result["structural_alerts"] > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
