#!/usr/bin/env python3
"""Quarantine deterministic W/M/Y duplicate buckets and keep the latest label.

N0's full-store scan proved that a canonical W/M/Y series can contain more than
one UTC-midnight label in the same calendar bucket. Those rows cannot coexist in
one logical series. This repair keeps the greatest timestamp in each bucket and
copies every superseded row to a reasoned quarantine before atomically replacing
the canonical file. Choosing a price by comparison, coercing OHLCV, and provider
requery are intentionally rejected: the defect is coordinate multiplicity, not
an unverified price-value mismatch.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import sys
from collections import defaultdict
from dataclasses import asdict, dataclass
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SCANNER = ROOT / "scripts/scan-candle-integrity.py"
OPERATION = "n0-bucket-duplicates-20260904"


def _load_scanner():
    spec = importlib.util.spec_from_file_location("n0_candle_integrity_scanner", SCANNER)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


SCANNER_MODULE = _load_scanner()


@dataclass(frozen=True)
class RejectedBucketRow:
    line: int
    bucket: str
    timestamp: int
    retained_timestamp: int
    row_sha256: str
    row: str


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=ROOT / "data/candle-store")
    parser.add_argument("--scan-report", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--apply", action="store_true")
    return parser


def _atomic_bytes(path: Path, body: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_bytes(body)
    temporary.replace(path)


def _sha256(body: bytes) -> str:
    return hashlib.sha256(body).hexdigest()


def _validated_rows(relative: Path, body: bytes) -> tuple[list[bytes], dict[str, list[int]]]:
    period = SCANNER_MODULE._period(relative)
    if period not in {"W", "M", "Y"}:
        raise RuntimeError(f"duplicate-bucket repair received non-period file: {relative}")
    rows = body.splitlines()
    buckets: dict[str, list[int]] = defaultdict(list)
    previous: int | None = None
    for index, row in enumerate(rows):
        columns = row.split(b",")
        reason, timestamp = SCANNER_MODULE._reason(columns, previous, period, None)
        if reason:
            raise RuntimeError(f"{relative}:{index + 1}: non-duplicate invariant: {reason}")
        assert timestamp is not None
        previous = timestamp
        bucket = SCANNER_MODULE._bucket_key(timestamp, period)
        if bucket is None:
            raise RuntimeError(f"{relative}:{index + 1}: bucket cannot be parsed")
        buckets[bucket].append(index)
    return rows, buckets


def repair(args: argparse.Namespace) -> dict[str, object]:
    root = args.root.resolve()
    scan_report = json.loads(args.scan_report.read_text(encoding="utf-8"))
    reasons = {key for key, count in scan_report.get("by_reason", {}).items() if count}
    if reasons - {"duplicate_bucket"}:
        raise RuntimeError(f"scan contains non-duplicate findings; refuse mixed repair: {sorted(reasons)}")

    files: list[dict[str, object]] = []
    pending: list[tuple[Path, bytes, list[RejectedBucketRow]]] = []
    rejected_total = 0
    for relative_text in scan_report.get("anomaly_files", []):
        relative = Path(relative_text)
        path = root / relative
        if not path.is_file() or "_quarantine" in relative.parts:
            raise RuntimeError(f"canonical scan target disappeared or is invalid: {relative}")
        before = path.read_bytes()
        rows, buckets = _validated_rows(relative, before)
        rejected: list[RejectedBucketRow] = []
        rejected_indexes: set[int] = set()
        for bucket, indexes in buckets.items():
            if len(indexes) < 2:
                continue
            retained_index = indexes[-1]
            retained_timestamp = int(rows[retained_index].split(b",", 1)[0])
            for index in indexes[:-1]:
                raw = rows[index]
                rejected_indexes.add(index)
                rejected.append(
                    RejectedBucketRow(
                        line=index + 1,
                        bucket=bucket,
                        timestamp=int(raw.split(b",", 1)[0]),
                        retained_timestamp=retained_timestamp,
                        row_sha256=_sha256(raw),
                        row=raw.decode("utf-8", "replace")[:500],
                    )
                )
        if not rejected:
            continue
        after_rows = [row for index, row in enumerate(rows) if index not in rejected_indexes]
        after = b"\n".join(after_rows) + (b"\n" if after_rows else b"")

        seen: set[str] = set()
        previous = None
        period = SCANNER_MODULE._period(relative)
        for index, row in enumerate(after_rows):
            reason, previous = SCANNER_MODULE._reason(row.split(b","), previous, period, seen)
            if reason:
                raise RuntimeError(f"staged repair is still invalid: {relative}:{index + 1}: {reason}")

        rejected_total += len(rejected)
        files.append(
            {
                "path": relative.as_posix(),
                "period": period,
                "before_rows": len(rows),
                "after_rows": len(after_rows),
                "rejected_rows": len(rejected),
                "before_sha256": _sha256(before),
                "after_sha256": _sha256(after),
                "first_rejected_timestamp": rejected[0].timestamp,
                "last_rejected_timestamp": rejected[-1].timestamp,
            }
        )
        pending.append((path, after, rejected))

    report: dict[str, object] = {
        "schema_version": 1,
        "operation": OPERATION,
        "status": "applied" if args.apply else "planned",
        "reason": "duplicate logical W/M/Y bucket; latest UTC-midnight label retained",
        "root": str(root),
        "source_scan": str(args.scan_report.resolve()),
        "files_changed": len(files),
        "rejected_rows": rejected_total,
        "files": files,
    }
    encoded = (json.dumps(report, ensure_ascii=False, indent=2) + "\n").encode()
    _atomic_bytes(args.report, encoded)

    if args.apply and pending:
        quarantine = root / "_quarantine" / OPERATION
        _atomic_bytes(quarantine / "reason.json", encoded)
        for path, after, rejected in pending:
            relative = path.relative_to(root)
            target = (quarantine / relative).with_suffix(".csv.rejected.tsv")
            body = "line\tbucket\ttimestamp\tretained_timestamp\trow_sha256\trow\n" + "".join(
                f"{row.line}\t{row.bucket}\t{row.timestamp}\t{row.retained_timestamp}\t"
                f"{row.row_sha256}\t{row.row}\n"
                for row in rejected
            )
            _atomic_bytes(target, body.encode())
        for path, after, _ in pending:
            _atomic_bytes(path, after)
    return report


def main() -> int:
    report = repair(_parser().parse_args())
    print(
        json.dumps(
            {
                "status": report["status"],
                "files_changed": report["files_changed"],
                "rejected_rows": report["rejected_rows"],
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
