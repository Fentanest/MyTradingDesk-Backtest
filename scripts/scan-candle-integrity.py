#!/usr/bin/env python3
"""Repo-wide candle-store integrity scanner (Track E-DQ / N0).

Every OHLCV CSV below the supplied root is inspected. Besides row shape and
OHLC invariants, N0 verifies UTC-midnight period stamps, duplicate W/M/Y
buckets, exchange-axis-aware empty-file inventory, and a stable snapshot. A file whose inode,
size, or mtime changes while it is read is hashed and rescanned until one read
is stable; the report never silently combines two writer generations.

When an NXT raw archive is supplied, the scanner also performs a read-only
ledger audit. Missing store coordinates, raw/store value differences, ghost
coordinates, pre-open rows, and long KRX=NXT stretches are classifications,
not automatic corruption. Provider-wide requery is intentionally absent.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import sys
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass
from datetime import datetime, timedelta, timezone
from multiprocessing import Pool
from pathlib import Path
from typing import Any

KST = timezone(timedelta(hours=9))
NXT_OPEN_MINUTE = 8 * 60
NXT_LAUNCH_DAY = "20250304"
LONG_IDENTICAL_MIN = 20


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    reason: str
    timestamp: str
    row: str


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path("data/candle-store"))
    parser.add_argument("--report", type=Path)
    parser.add_argument("--max-details", type=int, default=200)
    parser.add_argument("--workers", type=int, default=min(8, os.cpu_count() or 1))
    parser.add_argument("--snapshot-retries", type=int, default=3)
    parser.add_argument(
        "--nxt-archive-root",
        type=Path,
        default=Path("data/nxt-archiver/archive"),
        help="NXT raw archive root; omitted/missing means structural scan only",
    )
    parser.add_argument("--quiet", action="store_true")
    return parser


def _period(relative: Path) -> str:
    for part in reversed(relative.parts[:-1]):
        if part in {"D", "W", "M", "Y"} or part.endswith("m"):
            return part
    return ""


def _bucket_key(timestamp: int, period: str) -> str | None:
    try:
        day = datetime.fromtimestamp(timestamp, timezone.utc)
    except (OverflowError, OSError, ValueError):
        return None
    if period == "W":
        iso = day.isocalendar()
        return f"{iso.year:04d}-W{iso.week:02d}"
    if period == "M":
        return day.strftime("%Y-%m")
    if period == "Y":
        return day.strftime("%Y")
    return None


def _reason(
    columns: list[bytes],
    previous_ts: int | None,
    period: str = "",
    seen_buckets: set[str] | None = None,
) -> tuple[str, int | None]:
    if len(columns) not in (6, 10):
        return "invalid_shape", previous_ts
    try:
        timestamp = int(columns[0])
    except ValueError:
        return "unparseable_timestamp", previous_ts
    try:
        open_value, high, low, close, volume = (float(value) for value in columns[1:6])
    except ValueError:
        return "unparseable_number", timestamp
    if timestamp <= 0:
        return "nonpositive_timestamp", timestamp
    if previous_ts is not None and timestamp <= previous_ts:
        return "timestamp_not_strictly_increasing", timestamp
    if not all(math.isfinite(value) for value in (open_value, high, low, close)):
        return "nonfinite_price", timestamp
    if min(open_value, high, low, close) <= 0:
        return "nonpositive_price", timestamp
    if not math.isfinite(volume):
        return "nonfinite_volume", timestamp
    if volume < 0:
        return "negative_volume", timestamp
    if volume > 0 and (low > min(open_value, close) or max(open_value, close) > high):
        return "ohlc_outside_range", timestamp
    if period == "D" and timestamp % 86_400 != 0:
        return "daily_stamp_not_utc_midnight", timestamp
    if period in {"W", "M", "Y"}:
        if timestamp % 86_400 != 0:
            return "bucket_label_not_utc_midnight", timestamp
        bucket = _bucket_key(timestamp, period)
        if bucket is None:
            return "unparseable_bucket_label", timestamp
        if seen_buckets is not None:
            if bucket in seen_buckets:
                return "duplicate_bucket", timestamp
            seen_buckets.add(bucket)
    return "", timestamp


def _family(relative: Path) -> str:
    return relative.parts[0] if relative.parts else "unknown"


def _inventory_axis(relative: Path) -> str:
    """Return the stored exchange/source axis without guessing missing path parts."""
    return relative.parts[1] if len(relative.parts) > 1 else "unknown"


def _path_state(path: Path) -> dict[str, int] | None:
    try:
        stat = path.stat()
    except OSError:
        return None
    return {
        "inode": int(stat.st_ino),
        "size": int(stat.st_size),
        "mtime_ns": int(stat.st_mtime_ns),
    }


def _quarantine_approval_errors(root: Path) -> list[str]:
    errors: list[str] = []
    for directory in sorted(path for path in root.rglob("_quarantine") if path.is_dir()):
        files = [path for path in directory.rglob("*") if path.is_file()]
        if files and not any(path.suffix == ".json" for path in files):
            errors.append(
                f"{directory}: quarantine has files but no JSON reason record "
                "(owner=writer_or_repair_operator)"
            )
    return errors


def _nxt_candidate(relative: Path, timestamp: int) -> tuple[str, str] | None:
    parts = relative.parts
    if len(parts) < 4 or parts[0:2] != ("equity", "nxt"):
        return None
    period = _period(relative)
    try:
        if period.endswith("m"):
            local = datetime.fromtimestamp(timestamp, timezone.utc).astimezone(KST)
            day = local.strftime("%Y%m%d")
            if day < NXT_LAUNCH_DAY:
                return "nxt_prelaunch_row", f"{day} {local:%H:%M}"
            if local.hour * 60 + local.minute < NXT_OPEN_MINUTE:
                return "nxt_preopen_row", f"{day} {local:%H:%M} KST"
        elif period in {"D", "W", "M", "Y"}:
            day = datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d")
            if day < NXT_LAUNCH_DAY:
                return "nxt_prelaunch_row", day
    except (OverflowError, OSError, ValueError):
        return None
    return None


def _scan_file(task: tuple[str, str, int]) -> dict[str, object]:
    path_text, relative_text, detail_limit = task
    path = Path(path_text)
    relative = Path(relative_text)
    counts: Counter[str] = Counter()
    details: list[Finding] = []
    candidates: Counter[str] = Counter()
    candidate_details: list[dict[str, object]] = []
    scanned_rows = 0
    previous_ts: int | None = None
    seen_buckets: set[str] = set()
    period = _period(relative)
    digest = hashlib.sha256()
    opened_state: dict[str, int] | None = None
    closed_state: dict[str, int] | None = None
    try:
        with path.open("rb") as handle:
            stat = os.fstat(handle.fileno())
            opened_state = {
                "inode": int(stat.st_ino),
                "size": int(stat.st_size),
                "mtime_ns": int(stat.st_mtime_ns),
            }
            for line_number, raw in enumerate(handle, start=1):
                digest.update(raw)
                scanned_rows += 1
                stripped = raw.rstrip(b"\r\n")
                columns = stripped.split(b",")
                reason, current_ts = _reason(columns, previous_ts, period, seen_buckets)
                if current_ts is not None:
                    previous_ts = current_ts
                if reason:
                    counts[reason] += 1
                    if len(details) < detail_limit:
                        timestamp = columns[0].decode("ascii", "replace") if columns else ""
                        details.append(
                            Finding(
                                path=relative.as_posix(),
                                line=line_number,
                                reason=reason,
                                timestamp=timestamp,
                                row=stripped.decode("utf-8", "replace")[:500],
                            )
                        )
                if current_ts is not None:
                    candidate = _nxt_candidate(relative, current_ts)
                    if candidate:
                        candidate_reason, coordinate = candidate
                        candidates[candidate_reason] += 1
                        if len(candidate_details) < detail_limit:
                            candidate_details.append(
                                {
                                    "path": relative.as_posix(),
                                    "line": line_number,
                                    "reason": candidate_reason,
                                    "timestamp": current_ts,
                                    "coordinate": coordinate,
                                }
                            )
            stat = os.fstat(handle.fileno())
            closed_state = {
                "inode": int(stat.st_ino),
                "size": int(stat.st_size),
                "mtime_ns": int(stat.st_mtime_ns),
            }
    except OSError as error:
        counts["file_read_error"] += 1
        if detail_limit:
            details.append(
                Finding(
                    path=relative.as_posix(),
                    line=0,
                    reason="file_read_error",
                    timestamp="",
                    row=str(error)[:500],
                )
            )
    return {
        "rows": scanned_rows,
        "counts": dict(counts),
        "family": _family(relative),
        "period": period,
        "path": relative.as_posix(),
        "details": details,
        "sha256": digest.hexdigest(),
        "opened_state": opened_state,
        "closed_state": closed_state,
        "nxt_candidates": dict(candidates),
        "nxt_candidate_details": candidate_details,
    }


def _stable_results(
    root: Path,
    tasks: list[tuple[str, str, int]],
    results: list[dict[str, object]],
    initial: dict[str, dict[str, int] | None],
    snapshot_retries: int,
) -> tuple[list[dict[str, object]], list[dict[str, object]], list[str]]:
    task_by_path = {task[1]: task for task in tasks}
    changes: list[dict[str, object]] = []
    unstable: list[str] = []
    for index, result in enumerate(results):
        relative = str(result["path"])
        path = root / relative
        after = _path_state(path)
        internally_stable = result["opened_state"] == result["closed_state"]
        if initial.get(relative) == after and internally_stable:
            continue
        before_hash = str(result["sha256"])
        attempts = 0
        stable = False
        while attempts < max(1, snapshot_retries):
            attempts += 1
            before = _path_state(path)
            refreshed = _scan_file(task_by_path[relative])
            final = _path_state(path)
            results[index] = refreshed
            if before == final and refreshed["opened_state"] == refreshed["closed_state"]:
                stable = True
                after = final
                break
        changes.append(
            {
                "path": relative,
                "initial": initial.get(relative),
                "final": after,
                "sha256_first_read": before_hash,
                "sha256_stable_read": str(results[index]["sha256"]),
                "attempts": attempts,
                "stable": stable,
            }
        )
        if not stable:
            unstable.append(relative)
    return results, changes, unstable


def _read_store_daily(path: Path) -> dict[int, tuple[float, float, float, float, float]]:
    rows: dict[int, tuple[float, float, float, float, float]] = {}
    try:
        with path.open(encoding="utf-8") as source:
            for raw in source:
                parts = raw.strip().split(",")
                if len(parts) not in (6, 10):
                    continue
                try:
                    values = tuple(float(value) for value in parts[1:6])
                    rows[int(parts[0])] = values  # type: ignore[assignment]
                except ValueError:
                    continue
    except OSError:
        return {}
    return rows


def _raw_nxt_ledger(archive_root: Path) -> dict[str, Any]:
    trades: dict[str, dict[int, tuple[float, float, float, float, float]]] = defaultdict(dict)
    no_trade: dict[str, set[int]] = defaultdict(set)
    listed: set[tuple[int, str]] = set()
    days: list[str] = []
    files = sorted((archive_root / "raw").glob("bt_????????.json"))
    for path in files:
        day = path.stem.removeprefix("bt_")
        try:
            timestamp = int(
                datetime.strptime(day, "%Y%m%d").replace(tzinfo=timezone.utc).timestamp()
            )
            payload = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, json.JSONDecodeError):
            continue
        days.append(day)
        for row in payload.get("brdinfoTimeList") or []:
            raw_code = str(row.get("isuSrdCd") or "").strip()
            if len(raw_code) != 7 or not raw_code.startswith("A"):
                continue
            code = raw_code[1:]
            listed.add((timestamp, code))
            try:
                values = (
                    float(row.get("oppr") or 0),
                    float(row.get("hgpr") or 0),
                    float(row.get("lwpr") or 0),
                    float(row.get("curPrc") or 0),
                    float(row.get("accTdQty") or 0),
                )
            except (TypeError, ValueError):
                values = (0.0, 0.0, 0.0, 0.0, 0.0)
            if values[4] > 0:
                trades[code][timestamp] = values
            else:
                no_trade[code].add(timestamp)
    return {
        "trades": trades,
        "no_trade": no_trade,
        "listed": listed,
        "days": sorted(set(days)),
        "files": len(files),
    }


def _nxt_ledger_audit(root: Path, archive_root: Path, max_details: int) -> dict[str, object]:
    if not (archive_root / "raw").is_dir():
        return {"enabled": False, "reason": "raw_archive_missing"}
    ledger = _raw_nxt_ledger(archive_root)
    days: list[str] = ledger["days"]
    if not days:
        return {"enabled": False, "reason": "raw_archive_empty"}
    start_ts = int(datetime.strptime(days[0], "%Y%m%d").replace(tzinfo=timezone.utc).timestamp())
    end_ts = int(datetime.strptime(days[-1], "%Y%m%d").replace(tzinfo=timezone.utc).timestamp())
    trades: dict[str, dict[int, tuple[float, float, float, float, float]]] = ledger["trades"]
    no_trade: dict[str, set[int]] = ledger["no_trade"]
    listed: set[tuple[int, str]] = ledger["listed"]
    counts: Counter[str] = Counter()
    examples: dict[str, list[dict[str, object]]] = defaultdict(list)
    nxt_dir = root / "equity" / "nxt" / "D"
    krx_dir = root / "equity" / "krx" / "D"
    store_codes = {path.stem for path in nxt_dir.glob("*.csv")} if nxt_dir.is_dir() else set()
    all_codes = sorted(store_codes | set(trades) | set(no_trade))

    def record(kind: str, item: dict[str, object], amount: int = 1) -> None:
        counts[kind] += amount
        if len(examples[kind]) < max_details:
            examples[kind].append(item)

    for code in all_codes:
        nxt_rows = _read_store_daily(nxt_dir / f"{code}.csv")
        for timestamp, raw_values in trades.get(code, {}).items():
            stored = nxt_rows.get(timestamp)
            day = datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d")
            if stored is None:
                record("raw_trade_missing_in_store", {"date": day, "code": code})
                continue
            price_off = any(abs(stored[i] - raw_values[i]) > 0.5 for i in range(4))
            volume_off = abs(stored[4] - raw_values[4]) > max(raw_values[4], 1.0) * 0.001
            if price_off or volume_off:
                record(
                    "raw_store_value_mismatch",
                    {"date": day, "code": code, "store": stored, "raw": raw_values},
                )
        for timestamp in no_trade.get(code, set()):
            if timestamp not in nxt_rows:
                record(
                    "raw_expected_empty_no_trade",
                    {
                        "date": datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d"),
                        "code": code,
                    },
                )
        for timestamp in nxt_rows:
            if timestamp < start_ts or timestamp > end_ts:
                record(
                    "outside_raw_coverage",
                    {
                        "date": datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d"),
                        "code": code,
                    },
                )
            elif (timestamp, code) not in listed:
                record(
                    "raw_ledger_ghost_candidate",
                    {
                        "date": datetime.fromtimestamp(timestamp, timezone.utc).strftime("%Y%m%d"),
                        "code": code,
                    },
                )

        krx_rows = _read_store_daily(krx_dir / f"{code}.csv")
        run: list[int] = []

        def flush_identical() -> None:
            if len(run) >= LONG_IDENTICAL_MIN:
                record(
                    "krx_nxt_long_identical_run",
                    {
                        "code": code,
                        "rows": len(run),
                        "from": datetime.fromtimestamp(run[0], timezone.utc).strftime("%Y%m%d"),
                        "to": datetime.fromtimestamp(run[-1], timezone.utc).strftime("%Y%m%d"),
                    },
                )
            run.clear()

        for timestamp in sorted(set(nxt_rows) & set(krx_rows)):
            if nxt_rows[timestamp] == krx_rows[timestamp]:
                run.append(timestamp)
            else:
                flush_identical()
        flush_identical()

    return {
        "enabled": True,
        "archive_root": str(archive_root.resolve()),
        "raw_files": ledger["files"],
        "coverage": {"from": days[0], "to": days[-1]},
        "counts": dict(sorted(counts.items())),
        "examples": dict(sorted(examples.items())),
        "notes": {
            "value_mismatch": "suspect only: raw price versus adjusted store and source-volume tolerances differ",
            "ghost": "strong suspect only until exact t8451 K/N historical requery confirms it",
            "identical": f"same values are normal; only runs of {LONG_IDENTICAL_MIN}+ shared D coordinates are candidates",
        },
    }


def scan(
    root: Path,
    max_details: int,
    workers: int | None = None,
    *,
    snapshot_retries: int = 3,
    nxt_archive_root: Path | None = None,
) -> dict[str, object]:
    root = root.resolve()
    counts: Counter[str] = Counter()
    families: Counter[str] = Counter()
    files_with_findings: set[str] = set()
    details: list[Finding] = []
    excluded_files = 0

    tasks: list[tuple[str, str, int]] = []
    initial: dict[str, dict[str, int] | None] = {}
    for path in sorted(root.rglob("*.csv")) if root.exists() else []:
        relative = path.relative_to(root)
        if "_quarantine" in relative.parts:
            excluded_files += 1
            continue
        if relative.parts and relative.parts[0] == "investor-flow":
            excluded_files += 1
            continue
        relative_text = relative.as_posix()
        initial[relative_text] = _path_state(path)
        tasks.append((str(path), relative_text, min(max_details, 10)))

    requested_workers = min(max(workers or 1, 1), 32)
    if len(tasks) <= 16 or requested_workers == 1:
        results = list(map(_scan_file, tasks))
    else:
        with Pool(processes=requested_workers) as pool:
            results = list(pool.imap(_scan_file, tasks, chunksize=32))
    results, snapshot_changes, unstable_files = _stable_results(
        root, tasks, results, initial, snapshot_retries
    )

    scanned_rows = 0
    empty_files: list[str] = []
    empty_inventory: Counter[str] = Counter()
    nxt_candidates: Counter[str] = Counter()
    nxt_candidate_details: list[dict[str, object]] = []
    for result in results:
        scanned_rows += int(result["rows"])
        relative = str(result["path"])
        if int(result["rows"]) == 0:
            empty_files.append(relative)
            axis = _inventory_axis(Path(relative))
            empty_inventory[
                f"{result['family']}/{axis}/{result['period'] or 'unknown'}"
            ] += 1
        file_counts = Counter(result["counts"])
        counts.update(file_counts)
        anomaly_count = sum(file_counts.values())
        if anomaly_count:
            families[str(result["family"])] += anomaly_count
            files_with_findings.add(relative)
            remaining = max(0, max_details - len(details))
            details.extend(result["details"][:remaining])
        nxt_candidates.update(result["nxt_candidates"])
        remaining = max(0, max_details - len(nxt_candidate_details))
        nxt_candidate_details.extend(result["nxt_candidate_details"][:remaining])

    archive = nxt_archive_root.resolve() if nxt_archive_root is not None else None
    nxt_audit = (
        _nxt_ledger_audit(root, archive, max_details)
        if archive is not None
        else {"enabled": False, "reason": "not_requested"}
    )
    ledger_counts = Counter(nxt_audit.get("counts", {}))
    suspect_count = (
        ledger_counts["raw_store_value_mismatch"]
        + ledger_counts["raw_ledger_ghost_candidate"]
        + ledger_counts["krx_nxt_long_identical_run"]
        + sum(nxt_candidates.values())
    )
    classifications = {
        "confirmed_invalid": {
            "count": sum(counts.values()),
            "basis": "deterministic CSV/OHLC/timestamp/bucket invariant",
        },
        "suspect": {
            "count": suspect_count,
            "basis": "raw mismatch/ghost, long identical KRX-NXT run, or NXT pre-open/prelaunch candidate; no quarantine without exact requery",
        },
        "missing_retryable": {
            "count": ledger_counts["raw_trade_missing_in_store"],
            "basis": "NXT raw ledger has a positive-volume coordinate absent from store",
        },
        "expected_empty/no_trade": {
            "count": ledger_counts["raw_expected_empty_no_trade"],
            "basis": "NXT raw ledger lists the code with zero volume and store has no row",
        },
        "coverage_unattainable": {
            "count": ledger_counts["outside_raw_coverage"],
            "basis": "store coordinate lies outside the available NXT raw archive window",
        },
    }
    approval_errors = _quarantine_approval_errors(root)
    return {
        "schema_version": 2,
        "root": str(root),
        "scanned_files": len(tasks),
        "scanned_rows": scanned_rows,
        "excluded_files": excluded_files,
        "anomaly_rows": sum(counts.values()),
        "files_with_anomalies": len(files_with_findings),
        "anomaly_files": sorted(files_with_findings),
        "by_reason": dict(sorted(counts.items())),
        "by_family": dict(sorted(families.items())),
        "empty_file_count": len(empty_files),
        "empty_inventory": dict(sorted(empty_inventory.items())),
        "empty_files": empty_files[:max_details],
        "snapshot": {
            "protocol": "stat+sha256 read; changed files re-read until inode/size/mtime stable",
            "changed_during_scan": len(snapshot_changes),
            "rechecked": snapshot_changes[:max_details],
            "unstable_files": unstable_files,
        },
        "nxt_structural_candidates": {
            "counts": dict(sorted(nxt_candidates.items())),
            "examples": nxt_candidate_details,
        },
        "nxt_ledger_audit": nxt_audit,
        "classifications": classifications,
        "quarantine_approval_errors": approval_errors,
        "details": [asdict(item) for item in details],
    }


def main() -> int:
    args = _parser().parse_args()
    archive = args.nxt_archive_root if args.nxt_archive_root.exists() else None
    report = scan(
        args.root,
        max(args.max_details, 0),
        args.workers,
        snapshot_retries=max(args.snapshot_retries, 1),
        nxt_archive_root=archive,
    )
    encoded = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        temporary = args.report.with_suffix(args.report.suffix + ".tmp")
        temporary.write_text(encoded, encoding="utf-8")
        temporary.replace(args.report)
    if not args.quiet:
        sys.stdout.write(encoded)
    if report["quarantine_approval_errors"] or report["snapshot"]["unstable_files"]:
        return 2
    return 1 if report["anomaly_rows"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
