#!/usr/bin/env python3
"""Summarize read-only LS coordinator t8452 terminal events by caller/lane/result.

The coordinator's queue_wait_ms is admission delay; broker_wait_ms is its
transport wait. This script never opens a broker connection or changes a ledger.
"""

import argparse
import hashlib
import json
from pathlib import Path


def percentile(values: list[int], percent: int) -> int:
    ordered = sorted(values)
    return ordered[max(0, (len(ordered) * percent + 99) // 100 - 1)]


def summarize(path: Path, sample_kind: str) -> dict:
    raw = path.read_bytes()
    cells: dict[tuple[str, str, str], list[tuple[int, int]]] = {}
    t8452_events = 0
    excluded = 0
    for line in raw.splitlines():
        if not line.strip():
            continue
        event = json.loads(line)
        if event.get("kind") != "send_terminal" or event.get("tr") != "t8452":
            continue
        t8452_events += 1
        response = event.get("response")
        if not isinstance(response, dict):
            excluded += 1
            continue
        admission = response.get("queue_wait_ms")
        transport = response.get("broker_wait_ms")
        if any(type(value) is not int or value < 0 for value in (admission, transport)):
            excluded += 1
            continue
        key = (str(event.get("caller", "unknown")), str(event.get("lane", "unknown")),
               str(response.get("result", "unknown")))
        cells.setdefault(key, []).append((admission, transport))
    result = {
        "schema_version": 1,
        "tr": "t8452",
        "sample_kind": sample_kind,
        "input_sha256": hashlib.sha256(raw).hexdigest(),
        "t8452_terminal_events": t8452_events,
        "excluded_missing_waits": excluded,
        "sample_count": sum(map(len, cells.values())),
        "cells": [],
    }
    for (caller, lane, outcome), samples in sorted(cells.items()):
        admission = [sample[0] for sample in samples]
        transport = [sample[1] for sample in samples]
        result["cells"].append({
            "caller": caller,
            "lane": lane,
            "result": outcome,
            "sample_count": len(samples),
            "admission_wait_ms": {"p50": percentile(admission, 50), "p95": percentile(admission, 95), "max": max(admission)},
            "transport_wait_ms": {"p50": percentile(transport, 50), "p95": percentile(transport, 95), "max": max(transport)},
        })
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ledger", type=Path, required=True)
    parser.add_argument("--sample-kind", choices=("isolated_fixture", "isolated_replay"), default="isolated_fixture")
    args = parser.parse_args()
    result = summarize(args.ledger, args.sample_kind)
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["sample_count"] else 2


if __name__ == "__main__":
    raise SystemExit(main())
