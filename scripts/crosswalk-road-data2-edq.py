#!/usr/bin/env python3
"""Crosswalk persisted ROAD-DATA-2 row IDs to the E-DQ repair manifests.

Conclusion: only row identities retained in the ROAD journal may be joined.
The last unchanged 4,687-row snapshot retained 100 negative-price, 100
negative-volume, and all 74 intraday-envelope identities.  Inferring the
remaining identities from the later E-DQ candidate pool is rejected because
162 additional negative-price rows appeared before E-DQ ran.  This tool reads
the store and quarantine but writes only the requested diagnostic manifest.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import tempfile
from collections import Counter
from pathlib import Path
from typing import Any

ROAD_REASONS = ("negative_price", "negative_volume", "ohlc_envelope")
EXPECTED_COUNTS = {
    "negative_price": 4_414,
    "negative_volume": 199,
    "ohlc_envelope": 74,
}


def _arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--journal",
        type=Path,
        default=Path("data/diagnostics/operations/candle-quality-alerts.jsonl"),
    )
    parser.add_argument(
        "--quarantine",
        type=Path,
        default=Path("data/candle-store/_quarantine/e-dq-20260902"),
    )
    parser.add_argument("--store", type=Path, default=Path("data/candle-store"))
    parser.add_argument("--output", type=Path)
    return parser.parse_args()


def _load_source_snapshot(path: Path) -> dict[str, Any]:
    candidates: list[dict[str, Any]] = []
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            payload = json.loads(line)
            counts = payload.get("counts", {})
            if all(counts.get(reason) == count for reason, count in EXPECTED_COUNTS.items()):
                candidates.append(payload)
    if not candidates:
        raise ValueError("ROAD journal has no exact 4,687-row source snapshot")
    # Scans are deterministic by path.  The last unchanged snapshot preserves
    # the largest sample without crossing into the later +162-row population.
    return max(
        candidates,
        key=lambda item: (
            sum(len(item.get("samples", {}).get(reason, [])) for reason in ROAD_REASONS),
            str(item.get("observed_at", "")),
        ),
    )


def _canonical_relative(source_path: str) -> str:
    marker = "/candle-store/"
    if marker not in source_path:
        raise ValueError(f"unexpected ROAD path: {source_path}")
    suffix = source_path.split(marker, 1)[1]
    return f"equity/{suffix}"


def _load_quarantine(root: Path) -> dict[tuple[str, int], dict[str, str]]:
    rows: dict[tuple[str, int], dict[str, str]] = {}
    for path in sorted(root.rglob("*.rejected.tsv")):
        relative = path.relative_to(root).as_posix().removesuffix(".rejected.tsv")
        with path.open(encoding="utf-8", newline="") as handle:
            for item in csv.DictReader(handle, delimiter="\t"):
                key = (relative, int(item["timestamp"]))
                if key in rows:
                    raise ValueError(f"duplicate E-DQ identity: {key}")
                rows[key] = item
    return rows


def _restored_timestamps(store: Path, relative_paths: set[str]) -> dict[str, set[int]]:
    restored: dict[str, set[int]] = {}
    for relative in sorted(relative_paths):
        path = store / relative
        timestamps: set[int] = set()
        if path.exists():
            with path.open(encoding="utf-8", newline="") as handle:
                for row in csv.reader(handle):
                    if row:
                        timestamps.add(int(row[0]))
        restored[relative] = timestamps
    return restored


def build_manifest(journal: Path, quarantine: Path, store: Path) -> dict[str, Any]:
    snapshot = _load_source_snapshot(journal)
    quarantine_rows = _load_quarantine(quarantine)
    samples = snapshot.get("samples", {})
    identities: list[tuple[str, int, str, int]] = []
    for reason in ROAD_REASONS:
        for sample in samples.get(reason, []):
            identities.append(
                (
                    _canonical_relative(str(sample["path"])),
                    int(sample["ts"]),
                    reason,
                    int(sample["line"]),
                )
            )
    if len({(path, timestamp) for path, timestamp, _, _ in identities}) != len(identities):
        raise ValueError("ROAD samples contain duplicate row identities")

    restored = _restored_timestamps(store, {path for path, _, _, _ in identities})
    crosswalk: list[dict[str, Any]] = []
    matched = Counter()
    disposition_counts = Counter()
    for relative, timestamp, road_reason, source_line in sorted(identities):
        item = quarantine_rows.get((relative, timestamp))
        if item is None:
            raise ValueError(f"ROAD identity absent from E-DQ quarantine: {relative}:{timestamp}")
        disposition = "restored" if timestamp in restored[relative] else "quarantined_and_cut"
        matched[road_reason] += 1
        disposition_counts[disposition] += 1
        crosswalk.append(
            {
                "road_id": f"{relative}:{timestamp}",
                "road_reason": road_reason,
                "road_source_line": source_line,
                "edq_reason": item["reason"],
                "edq_disposition": item["disposition"],
                "terminal_disposition": disposition,
                "quarantined_row_sha256": hashlib.sha256(item["row"].encode()).hexdigest(),
            }
        )

    untraceable = {
        reason: EXPECTED_COUNTS[reason] - matched[reason] for reason in ROAD_REASONS
    }
    return {
        "schema_version": 1,
        "operation": "road-data2-to-e-dq-20260902",
        "status": "partial_exact_crosswalk",
        "source_snapshot": {
            "observed_at": snapshot["observed_at"],
            "structural_alerts": sum(EXPECTED_COUNTS.values()),
            "counts": EXPECTED_COUNTS,
            "journal": str(journal),
        },
        "target": {
            "quarantine": str(quarantine),
            "store": str(store),
            "operation": "e-dq-20260902",
        },
        "summary": {
            "source_rows": sum(EXPECTED_COUNTS.values()),
            "exactly_crosswalked": sum(matched.values()),
            "exactly_crosswalked_by_reason": dict(sorted(matched.items())),
            "terminal_dispositions": dict(sorted(disposition_counts.items())),
            "untraceable": sum(untraceable.values()),
            "untraceable_by_reason": untraceable,
        },
        "untraceable_reason": (
            "ROAD persisted aggregate counts but capped row samples; the later E-DQ pool "
            "also contains 162 additional negative-price rows, so unsampled IDs cannot "
            "be assigned without inference"
        ),
        "store_rows_written": 0,
        "rows": crosswalk,
    }


def _atomic_write(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def main() -> int:
    args = _arguments()
    manifest = build_manifest(args.journal, args.quarantine, args.store)
    if args.output:
        _atomic_write(args.output, manifest)
    print(json.dumps(manifest["summary"], ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
