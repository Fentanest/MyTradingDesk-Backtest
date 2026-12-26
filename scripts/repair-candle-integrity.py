#!/usr/bin/env python3
"""Audited E-DQ repair for canonical candle CSVs.

The operation never coerces OHLCV. A rejected row is replaced only by an exact
valid row from the paired KRX/NXT store or a checked LS g3204 requery response.
Otherwise that bad interval is cut from the canonical file and copied below
`_quarantine/e-dq-20260902` with a reason manifest. Every canonical replacement
uses a sibling temp plus rename. Run without `--apply` to produce a plan.
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Iterable

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _candle_repair_common import atomic_bytes as _atomic_bytes_common, build_parser, load_scanner  # noqa: E402


ROOT = Path(__file__).resolve().parents[1]
SCANNER = ROOT / "scripts/scan-candle-integrity.py"


def _load_scanner():
    return load_scanner(SCANNER, "candle_integrity_scanner")


SCANNER_MODULE = _load_scanner()


@dataclass(frozen=True)
class RejectedRow:
    path: str
    line: int
    reason: str
    timestamp: str
    row: str
    disposition: str


def _parser() -> argparse.ArgumentParser:
    def add_arguments(parser: argparse.ArgumentParser) -> None:
        parser.add_argument("--root", type=Path, default=ROOT / "data/candle-store")
        parser.add_argument("--requery-dir", type=Path)
        parser.add_argument("--scan-report", type=Path)
        parser.add_argument("--report", type=Path, required=True)
        parser.add_argument("--restore-quarantine", type=Path)
        parser.add_argument("--apply", action="store_true")
        parser.add_argument("--families", default="equity,index,derivatives,bonds")
        parser.add_argument("--require-us-requery", action="store_true")
    return build_parser(add_arguments)


def _read(path: Path) -> list[bytes]:
    return path.read_bytes().splitlines()


def _findings(rows: list[bytes]) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    previous = None
    for index, raw in enumerate(rows):
        reason, current = SCANNER_MODULE._reason(raw.split(b","), previous)
        if current is not None:
            previous = current
        if reason:
            found.append((index, reason))
    return found


def _row_valid(raw: bytes) -> bool:
    reason, _ = SCANNER_MODULE._reason(raw.split(b","), None)
    return not reason


def _timestamp(raw: bytes) -> int | None:
    try:
        return int(raw.split(b",", 1)[0])
    except (ValueError, IndexError):
        return None


def _row_map(rows: Iterable[bytes]) -> dict[int, bytes]:
    return {
        timestamp: row
        for row in rows
        if (timestamp := _timestamp(row)) is not None and _row_valid(row)
    }


def _paired_path(root: Path, relative: Path) -> Path | None:
    if len(relative.parts) < 2 or relative.parts[0] != "equity" or relative.parts[1] not in {"krx", "nxt"}:
        return None
    other = "nxt" if relative.parts[1] == "krx" else "krx"
    return root.joinpath("equity", other, *relative.parts[2:])


def _requery_path(requery_dir: Path | None, relative: Path) -> Path | None:
    if (
        requery_dir is None
        or len(relative.parts) < 4
        or relative.parts[0] != "equity"
        or relative.parts[1] not in {"krx", "nxt", "us"}
    ):
        return None
    exact = requery_dir / relative.with_suffix(".json")
    if exact.exists():
        return exact
    # Legacy flat probe artifacts are daily-only. Reusing them for W/M/Y can
    # collide on timestamps and silently inject a daily bar into another axis.
    return requery_dir / f"{relative.stem}.json" if relative.parts[2] == "D" else None


def _requery_rows(path: Path | None) -> tuple[dict[int, bytes], dict[int, str], dict[str, object]]:
    if path is None or not path.exists():
        return {}, {}, {}
    payload = json.loads(path.read_text(encoding="utf-8"))
    valid: dict[int, bytes] = {}
    invalid: dict[int, str] = {}
    for row in payload.get("rows", []):
        try:
            raw = (
                f"{int(row['ts'])},{row['open']},{row['high']},{row['low']},"
                f"{row['close']},{row['volume']}"
            ).encode()
        except (KeyError, TypeError, ValueError):
            continue
        timestamp = _timestamp(raw)
        reason, _ = SCANNER_MODULE._reason(raw.split(b","), None)
        if timestamp is None:
            continue
        if reason:
            invalid[timestamp] = reason
        else:
            valid[timestamp] = raw
    metadata = {
        "source": payload.get("source"),
        "symbol": payload.get("symbol"),
        "exchcd": payload.get("exchcd"),
        "pages": payload.get("pages"),
        "end_signal": payload.get("end_signal"),
    }
    return valid, invalid, metadata


def _atomic_bytes(path: Path, body: bytes) -> None:
    _atomic_bytes_common(path, body)


def _sample(rows: list[bytes], limit: int = 3) -> list[str]:
    return [row.decode("utf-8", "replace") for row in rows[:limit]]


def _ensure_legacy_investor_flow_quarantine_reason(root: Path) -> None:
    """Attach the missing reason record to the pre-existing delisting quarantine."""
    quarantine = root / "investor-flow/_quarantine"
    if not quarantine.exists() or any(path.suffix == ".json" for path in quarantine.rglob("*")):
        return
    canonical_manifest = root / "equity/_quarantine/008500-postdelist-manifest.json"
    payload: dict[str, object] = {
        "schema_version": 1,
        "owner": "e-dq-20260902",
        "reason": "pre-existing post-delisting investor-flow quarantine",
        "canonical_reason_record": canonical_manifest.relative_to(root).as_posix(),
    }
    if canonical_manifest.exists():
        payload["canonical_manifest"] = json.loads(canonical_manifest.read_text(encoding="utf-8"))
    _atomic_bytes(
        quarantine / "008500-postdelist-reason.json",
        (json.dumps(payload, ensure_ascii=False, indent=2) + "\n").encode(),
    )


def _stage_requery_restoration(
    root: Path,
    requery_dir: Path | None,
    quarantine: Path | None,
) -> tuple[list[dict[str, object]], list[tuple[Path, bytes]]]:
    """Restore only previously rejected timestamps that a checked requery fixes."""
    if requery_dir is None or quarantine is None or not quarantine.exists():
        return [], []
    restored: list[dict[str, object]] = []
    writes: list[tuple[Path, bytes]] = []
    for rejected_path in sorted(quarantine.rglob("*.csv.rejected.tsv")):
        relative_text = rejected_path.relative_to(quarantine).as_posix()
        relative = Path(relative_text.removesuffix(".rejected.tsv"))
        if relative.parts[:2] not in {("equity", "krx"), ("equity", "nxt"), ("equity", "us")}:
            continue
        source_path = _requery_path(requery_dir, relative)
        valid, _, metadata = _requery_rows(source_path)
        if not valid:
            continue
        rejected_timestamps: set[int] = set()
        for line in rejected_path.read_text(encoding="utf-8").splitlines()[1:]:
            columns = line.split("\t", 4)
            if len(columns) >= 3:
                try:
                    rejected_timestamps.add(int(columns[2]))
                except ValueError:
                    pass
        canonical_path = root / relative
        canonical = _row_map(_read(canonical_path)) if canonical_path.exists() else {}
        restored_timestamps = sorted(
            timestamp
            for timestamp in rejected_timestamps
            if timestamp in valid and timestamp not in canonical
        )
        if not restored_timestamps:
            continue
        for timestamp in restored_timestamps:
            canonical[timestamp] = valid[timestamp]
        after = [canonical[timestamp] for timestamp in sorted(canonical)]
        findings = _findings(after)
        if findings:
            raise RuntimeError(f"requery restoration still invalid: {relative}: {findings[:3]}")
        restored.append(
            {
                "path": relative.as_posix(),
                "restored_rows": len(restored_timestamps),
                "source": metadata.get("source"),
                "symbol": metadata.get("symbol"),
                "first_timestamp": restored_timestamps[0],
                "last_timestamp": restored_timestamps[-1],
            }
        )
        writes.append((canonical_path, b"\n".join(after) + b"\n"))
    return restored, writes


def repair(args: argparse.Namespace) -> dict[str, object]:
    root = args.root.resolve()
    allowed_families = {value.strip() for value in args.families.split(",") if value.strip()}
    rejected: list[RejectedRow] = []
    changed: list[dict[str, object]] = []
    by_reason: Counter[str] = Counter()
    dispositions: Counter[str] = Counter()
    missing_us_requery: list[str] = []
    requery_metadata: dict[str, object] = {}
    pending_writes: list[tuple[Path, bytes]] = []

    if args.scan_report:
        scan_report = json.loads(args.scan_report.read_text(encoding="utf-8"))
        candidates = [root / relative for relative in scan_report.get("anomaly_files", [])]
    else:
        candidates = sorted(root.rglob("*.csv"))

    for path in candidates:
        if not path.is_file():
            raise RuntimeError(f"scan report path disappeared: {path}")
        relative = path.relative_to(root)
        if "_quarantine" in relative.parts or not relative.parts:
            continue
        if relative.parts[0] == "investor-flow" or relative.parts[0] not in allowed_families:
            continue
        before = _read(path)
        findings = _findings(before)
        if not findings:
            continue

        replacement: dict[int, bytes] = {}
        counterpart = _paired_path(root, relative)
        if counterpart and counterpart.exists():
            replacement.update(_row_map(_read(counterpart)))

        requery_path = _requery_path(args.requery_dir, relative)
        requery, requery_invalid, metadata = _requery_rows(requery_path)
        if relative.parts[:2] == ("equity", "us"):
            if not requery:
                missing_us_requery.append(relative.as_posix())
            else:
                requery_metadata[relative.stem] = metadata

        finding_by_index = dict(findings)
        canonical: dict[int, bytes] = {}
        file_rejected: list[bytes] = []
        replaced_internal = 0
        replaced_requery = 0
        source_reproduced = 0

        for index, raw in enumerate(before):
            timestamp = _timestamp(raw)
            reason = finding_by_index.get(index)
            if reason is None and timestamp is not None:
                canonical[timestamp] = requery.get(timestamp, raw)
                continue

            by_reason[reason or "unparseable"] += 1
            disposition = "quarantine_and_cut"
            candidate = replacement.get(timestamp) if timestamp is not None else None
            if candidate is not None:
                canonical[timestamp] = candidate
                disposition = "replace_from_paired_venue"
                replaced_internal += 1
            elif timestamp is not None and timestamp in requery:
                canonical[timestamp] = requery[timestamp]
                disposition = "replace_from_ls_g3204"
                replaced_requery += 1
            elif timestamp is not None and timestamp in requery_invalid:
                disposition = "source_reproduced_quarantine_and_cut"
                source_reproduced += 1
            file_rejected.append(raw)
            dispositions[disposition] += 1
            rejected.append(
                RejectedRow(
                    path=relative.as_posix(),
                    line=index + 1,
                    reason=reason or "unparseable",
                    timestamp=str(timestamp or ""),
                    row=raw.decode("utf-8", "replace")[:500],
                    disposition=disposition,
                )
            )

        # A requery is authoritative inside its returned timestamps, but an
        # invalid provider row is never allowed to overwrite a valid canonical
        # row. Only valid g3204 rows participate in this merge.
        if requery:
            canonical.update(requery)
        after = [canonical[timestamp] for timestamp in sorted(canonical)]
        remaining = _findings(after)
        if remaining:
            raise RuntimeError(f"repair staging still invalid: {relative}: {remaining[:3]}")

        changed.append(
            {
                "path": relative.as_posix(),
                "before_rows": len(before),
                "after_rows": len(after),
                "anomaly_rows": len(findings),
                "replaced_from_paired_venue": replaced_internal,
                "replaced_from_ls_g3204": replaced_requery,
                "source_reproduced": source_reproduced,
                "cut_rows": len(file_rejected) - replaced_internal - replaced_requery,
                "before_sample": _sample(file_rejected),
                "after_sample": _sample([row for row in after if _timestamp(row) in {_timestamp(item) for item in file_rejected}]),
            }
        )
        pending_writes.append((path, b"\n".join(after) + (b"\n" if after else b"")))

    if args.require_us_requery and missing_us_requery:
        raise RuntimeError(
            f"{len(missing_us_requery)} US anomaly file(s) lack successful g3204 requery; "
            f"first={missing_us_requery[:5]}"
        )

    restored, restoration_writes = _stage_requery_restoration(
        root,
        args.requery_dir,
        getattr(args, "restore_quarantine", None),
    )
    report: dict[str, object] = {
        "schema_version": 1,
        "operation": "e-dq-20260902",
        "status": "applied" if args.apply else "planned",
        "root": str(root),
        "files_changed": len(changed),
        "anomaly_rows": len(rejected),
        "by_reason": dict(sorted(by_reason.items())),
        "dispositions": dict(sorted(dispositions.items())),
        "missing_us_requery": missing_us_requery,
        "requery_metadata": requery_metadata,
        "restored_from_requery": restored,
        "restored_rows": sum(int(item["restored_rows"]) for item in restored),
        "files": changed,
        "rejected_rows": [asdict(row) for row in rejected[:500]],
    }

    encoded = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    args.report.parent.mkdir(parents=True, exist_ok=True)
    temporary_report = args.report.with_suffix(args.report.suffix + ".tmp")
    temporary_report.write_text(encoded, encoding="utf-8")
    temporary_report.replace(args.report)

    if args.apply:
        _ensure_legacy_investor_flow_quarantine_reason(root)

    if args.apply and pending_writes:
        quarantine = root / "_quarantine/e-dq-20260902"
        quarantine.mkdir(parents=True, exist_ok=True)
        reason = quarantine / "reason.json"
        _atomic_bytes(reason, encoded.encode())
        for entry in rejected:
            target = quarantine / entry.path
            target = target.with_suffix(target.suffix + ".rejected.tsv")
            target.parent.mkdir(parents=True, exist_ok=True)
        grouped: dict[str, list[RejectedRow]] = {}
        for entry in rejected:
            grouped.setdefault(entry.path, []).append(entry)
        for relative, entries in grouped.items():
            target = (quarantine / relative).with_suffix(".csv.rejected.tsv")
            body = "line\treason\ttimestamp\tdisposition\trow\n" + "".join(
                f"{entry.line}\t{entry.reason}\t{entry.timestamp}\t{entry.disposition}\t{entry.row}\n"
                for entry in entries
            )
            _atomic_bytes(target, body.encode())
        for path, body in pending_writes:
            _atomic_bytes(path, body)
    if args.apply and restoration_writes:
        restoration_reason = getattr(args, "restore_quarantine", None) / "restore-reason.json"
        _atomic_bytes(restoration_reason, encoded.encode())
        for path, body in restoration_writes:
            _atomic_bytes(path, body)

    return report


def main() -> int:
    args = _parser().parse_args()
    report = repair(args)
    print(
        json.dumps(
            {
                "status": report["status"],
                "files_changed": report["files_changed"],
                "anomaly_rows": report["anomaly_rows"],
                "dispositions": report["dispositions"],
                "missing_us_requery": len(report["missing_us_requery"]),
                "restored_rows": report["restored_rows"],
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
