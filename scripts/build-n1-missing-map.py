#!/usr/bin/env python3
"""Build the N1 B-2 series-by-trading-date missing map from durable ledgers.

Conclusion: B-2 is a projection of the N1 dual ledgers plus the inherited N0
report. It must not rescan candle rows. ``partial`` and ``retry`` remain
recollection candidates, while ``terminal`` is evidence-only and can never be
silently returned to the retry queue. Empty NXT daily files are classified from
file size, the dated roster, and the current KR master only.

Rejected alternatives: rerunning the N0 full scanner would violate the
canonical no-duplicate-scan rule; treating every empty NXT file as retryable
would reintroduce calls for nonmembers; committing the large coordinate map
would make runtime evidence a source artifact. The JSONL map therefore lives
under ignored diagnostics and a checked report pins its SHA-256 and manifest.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from collections.abc import Iterable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "apps/open-trading-api/backtester"))
from lean_backend.candle_trash import is_trashed


def _collection_filter(root: Path):
    """Current collection visibility, distinct from retained market evidence.

    Unknown authority raises before output publication. Target/catalog documents
    are read once per market, and one trash record is read once per symbol.
    """
    markets = {}
    decisions = {}

    def visible(row):
        asset = str(row["asset"])
        market = {"equity_kr": "kr", "equity_us": "us"}.get(asset)
        if asset == "equity":
            market = str(row["market"])
        if market is None:
            return True
        if market not in {"kr", "us"}:
            raise ValueError("collection visibility unavailable: equity market")
        if not isinstance(row["symbol"], str) or not row["symbol"].strip():
            raise ValueError("collection visibility unavailable: symbol")
        symbol = row["symbol"].strip().upper()
        key = (market, symbol)
        if key in decisions:
            return decisions[key]
        if market not in markets:
            targets = _load_json(root / "shared/collection-targets" / f"{market}.json")
            catalog = _load_json(root / "shared/catalog" / market / "symbols.json")
            if (not isinstance(targets, dict)
                    or type(targets.get("version")) is not int
                    or not 0 <= targets["version"] < 2**64
                    or not isinstance(targets.get("updated_at"), str)
                    or targets.get("migrated_from") is not None and not isinstance(targets["migrated_from"], str)
                    or targets.get("mode") not in {"all", "list"}
                    or not isinstance(targets.get("symbols"), list)
                    or not isinstance(catalog, list) or not catalog):
                raise ValueError("collection visibility unavailable: targets/catalog")
            if any(not isinstance(row, dict)
                   or not isinstance(row.get("added_at"), str)
                   or row.get("exchange") is not None and not isinstance(row["exchange"], str)
                   for row in targets["symbols"]):
                raise ValueError("collection visibility unavailable: target symbol metadata")
            catalog_key = "code" if market == "kr" else "symbol"
            for rows, field in ((catalog, catalog_key), (targets["symbols"], "code")):
                if any(not isinstance(row, dict) or not isinstance(row.get(field), str) or not row[field].strip() for row in rows):
                    raise ValueError("collection visibility unavailable: symbol metadata")
            required = ("code", "name", "market") if market == "kr" else ("symbol", "exchcd", "exchange")
            if any(any(not isinstance(row.get(field), str) for field in required)
                   or market == "us" and (type(row.get("active")) is not bool
                       or not isinstance(row.get("source"), list)
                       or any(not isinstance(value, str) for value in row["source"]))
                   for row in catalog):
                raise ValueError("collection visibility unavailable: catalog metadata")
            known = {row[catalog_key].strip().upper() for row in catalog}
            listed = {str(row["code"]).strip().upper() for row in targets["symbols"]}
            markets[market] = targets["mode"], known, listed
        mode, known, listed = markets[market]
        trashed = is_trashed(root, market, symbol)
        decisions[key] = not trashed and symbol in known and (mode == "all" or symbol in listed) and not (market == "kr" and symbol == "008500")
        return decisions[key]

    return visible

MISSING_STATES = frozenset({"partial", "retry", "terminal"})
RECOLLECTABLE_STATES = frozenset({"partial", "retry"})
ALL_STATES = frozenset({"complete", "no_trade", *MISSING_STATES})


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--series-ledger", type=Path)
    parser.add_argument("--data-root", type=Path, help="collection targets/trash root; defaults to the series data root")
    parser.add_argument("--series-root", type=Path)
    parser.add_argument("--series-reader", type=Path)
    parser.add_argument("--scope", type=Path)
    parser.add_argument("--market-ledger", type=Path, required=True)
    parser.add_argument("--n0-report", type=Path)
    parser.add_argument("--nxt-roster", type=Path)
    parser.add_argument("--kr-master", type=Path)
    parser.add_argument("--nxt-d-dir", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--baseline-head", required=True)
    parser.add_argument("--series-ledger-ref")
    parser.add_argument("--market-ledger-ref")
    parser.add_argument("--output-ref")
    parser.add_argument("--max-scope-bytes", type=int, default=1024 * 1024)
    parser.add_argument("--max-market-bytes", type=int, default=16 * 1024 * 1024)
    parser.add_argument("--max-scope-coordinates", type=int, default=1000)
    parser.add_argument("--max-coordinate-bytes", type=int, default=8 * 1024 * 1024)
    return parser


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def _load_json(path: Path) -> Any:
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def _load_json_bounded(path: Path, cap: int) -> Any:
    if cap <= 0 or path.stat().st_size > cap:
        raise ValueError(f"bounded JSON input exceeds cap: {path}")
    with path.open("rb") as handle:
        raw = handle.read(cap + 1)
    if len(raw) > cap:
        raise ValueError(f"bounded JSON input grew beyond cap: {path}")
    return json.loads(raw)


def _canonical_line(value: Any) -> bytes:
    return (
        json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        + "\n"
    ).encode("utf-8")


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


def _market_index(
    path: Path, cap: int = 16 * 1024 * 1024
) -> tuple[dict[tuple[str, str, str], tuple[str, str]], dict[str, Any]]:
    """Index the market calendar for display/diagnostics only.

    User decision 2026-11-09: the calendar never locks collection planning. A
    missing/unreadable/inconsistent ledger is therefore not fatal; the original
    reason is preserved in ``read_error`` and per-coordinate diagnostics.
    """
    try:
        document = _load_json_bounded(path, cap)
        if document.get("schema_version") not in (1, 2):
            raise ValueError("market ledger schema_version must be 1 or 2")
        index: dict[tuple[str, str, str], tuple[str, str]] = {}
        states: Counter[str] = Counter()
        venues: Counter[str] = Counter()
        for entry in document.get("entries", []):
            key = (str(entry["market"]), str(entry["venue"]), str(entry["date"]))
            state = str(entry["state"])
            candidate = (state, str(entry["proof"]["proof_id"]))
            if key in index and index[key] != candidate:
                raise ValueError(f"conflicting market ledger entry: {key}")
            index[key] = candidate
            states[state] += 1
            venues[f"{key[0]}/{key[1]}"] += 1
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        return {}, {"read_error": f"{type(error).__name__}: {error}"}
    return index, {
        "schema_version": document["schema_version"],
        "generated_at": document.get("generated_at"),
        "entries": len(document.get("entries", [])),
        "states": dict(sorted(states.items())),
        "venues": dict(sorted(venues.items())),
    }


def _proof_usable(proof_id: str) -> bool:
    return bool(proof_id.strip()) and not proof_id.startswith("unavailable:")


def _calendar_diagnostic(
    calendar: tuple[str, str] | None, record_proof: str, market_meta: dict[str, Any]
) -> dict[str, str]:
    """Classify calendar evidence for one coordinate without gating it."""
    if "read_error" in market_meta:
        return {"status": "ledger_read_error", "reason": market_meta["read_error"]}
    if calendar is None:
        return {"status": "missing", "reason": "no market ledger entry for market/venue/date"}
    state, ledger_proof = calendar
    if not _proof_usable(record_proof) or not _proof_usable(ledger_proof):
        return {"status": "unavailable", "reason": "calendar proof id empty or unavailable"}
    if state != "confirmed_open":
        return {"status": "mismatch", "reason": f"market calendar state is {state}"}
    if ledger_proof != record_proof:
        return {"status": "mismatch", "reason": "series proof id differs from market ledger proof id"}
    return {"status": "bound", "reason": ""}


def _safe_sha256(path: Path) -> str | None:
    try:
        return _sha256(path)
    except OSError:
        return None


def _nxt_empty_stasis(
    roster_path: Path, master_path: Path, daily_dir: Path
) -> dict[str, Any]:
    roster = _load_json(roster_path)
    master = _load_json(master_path)
    covers_to = str(roster["covers_to"])
    roster_codes = roster["codes"]
    if not isinstance(roster_codes, dict):
        raise TypeError("NXT roster codes must be an object")
    current_master = {str(row["code"]) for row in master}
    current_roster = {
        str(code)
        for code, evidence in roster_codes.items()
        if str(evidence.get("last", "")) == covers_to
    }
    former_roster = set(roster_codes) - current_roster
    empty_codes = {
        path.stem
        for path in daily_dir.glob("*.csv")
        if path.is_file() and path.stat().st_size == 0
    }

    buckets = {
        "current_roster_and_master": empty_codes & current_roster & current_master,
        "former_roster_and_current_master": empty_codes
        & former_roster
        & current_master,
        "never_roster_and_current_master": (empty_codes - set(roster_codes))
        & current_master,
        "not_in_current_master": empty_codes - current_master,
    }
    union: set[str] = set()
    for name, codes in buckets.items():
        overlap = union & codes
        if overlap:
            raise ValueError(
                f"NXT empty classification overlap in {name}: {sorted(overlap)[:3]}"
            )
        union.update(codes)
    if union != empty_codes:
        raise ValueError("NXT empty classification is not exhaustive")

    return {
        "covers_to": covers_to,
        "roster_codes": len(roster_codes),
        "current_roster_codes": len(current_roster),
        "current_master_codes": len(current_master),
        "current_recollection_universe": len(current_roster & current_master),
        "former_roster_and_current_master_total": len(former_roster & current_master),
        "empty_daily_files": len(empty_codes),
        "empty_classification": {
            name: len(codes) for name, codes in sorted(buckets.items())
        },
        "retryable_empty_daily_files": len(buckets["current_roster_and_master"]),
        "classification_method": "file_size_plus_dated_roster_plus_current_master_no_row_scan",
    }


JQ_PROJECTION = r"""
({
  record_type: "source_meta",
  schema_version: .schema_version,
  reconciled_at: .reconciled_at,
  window_start: .window_start,
  window_end: .window_end,
  scan_complete: .scan_complete,
  stats: .stats
}),
(.series[] as $series
 | select(($series.dates | length) == 0)
 | {
     record_type: "undated_series",
     asset: $series.asset,
     market: $series.market,
     venue: $series.venue,
     symbol: $series.symbol,
     timeframe: $series.timeframe
   }),
(.series[] as $series
 | $series.dates[]
 | select(.expected == true or ((.observed_rows // 0) > 0))
 | {
     record_type: "coordinate",
     date_basis: (if .expected == true then "legacy_expected" else "observed_received" end),
     asset: $series.asset,
     market: $series.market,
     venue: $series.venue,
     symbol: $series.symbol,
     timeframe: $series.timeframe,
     trading_date: .trading_date,
     state: .state,
     disposition: (if .state == "terminal" then "terminal_evidence_only"
                   elif (.state == "partial" or .state == "retry") then "recollect_candidate"
                   else "satisfied" end),
     attempt_count: .attempt_count,
     next_retry_at: .next_retry_at,
     last_error_class: .last_error_class,
     proof_kind: .proof_kind,
     proof_id: .proof_id,
     request_hash: .request_hash,
     calendar_proof_id: .calendar_proof_id,
     observed_rows: .observed_rows,
     observed_rows_hash: .observed_rows_hash,
     store_ref: $series.store_ref,
     eligibility: $series.eligibility
   })
"""


def _build(args: argparse.Namespace) -> dict[str, Any]:
    required = ("series_ledger", "n0_report", "nxt_roster", "kr_master", "nxt_d_dir")
    missing = [name for name in required if getattr(args, name) is None]
    if missing:
        raise ValueError(f"full missing-map mode requires: {', '.join(missing)}")
    if shutil.which("jq") is None:
        raise RuntimeError("jq is required for bounded-memory ledger projection")
    if args.output.resolve() == args.manifest.resolve():
        raise ValueError("output and manifest paths must differ")

    collection_root = args.data_root or (args.series_ledger.parent.parent if args.series_ledger.parent.name == "candle-ingestion" else args.series_ledger.parent)
    visible = _collection_filter(collection_root)
    market, market_meta = _market_index(args.market_ledger, args.max_market_bytes)
    nxt = _nxt_empty_stasis(args.nxt_roster, args.kr_master, args.nxt_d_dir)
    state_coordinates: Counter[str] = Counter()
    state_series: dict[str, set[tuple[str, ...]]] = defaultdict(set)
    axis_coordinates: Counter[tuple[str, ...]] = Counter()
    axis_series: dict[tuple[str, ...], set[tuple[str, ...]]] = defaultdict(set)
    recollect_series: set[tuple[str, ...]] = set()
    all_coordinates: set[tuple[str, ...]] = set()
    meta: dict[str, Any] | None = None
    date_basis_counts: Counter[str] = Counter()
    calendar_status: Counter[str] = Counter()
    undated_series: list[dict[str, str]] = []

    args.output.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary_name = tempfile.mkstemp(
        prefix=f".{args.output.name}.", dir=args.output.parent
    )
    temporary = Path(temporary_name)
    process: subprocess.Popen[str] | None = None
    try:
        with os.fdopen(fd, "wb") as output_handle:
            process = subprocess.Popen(
                ["jq", "--compact-output", JQ_PROJECTION, str(args.series_ledger)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
            )
            assert process.stdout is not None
            for raw_line in process.stdout:
                record = json.loads(raw_line)
                record_type = record.pop("record_type")
                if record_type == "source_meta":
                    if meta is not None:
                        raise ValueError("series ledger emitted duplicate metadata")
                    meta = record
                    continue
                if record_type == "undated_series":
                    if visible(record):
                        undated_series.append(record)
                    continue

                if not visible(record):
                    continue
                state = str(record["state"])
                if state not in ALL_STATES:
                    raise ValueError(f"unknown series-date state: {state}")
                series_key = tuple(
                    str(record[key])
                    for key in ("asset", "market", "venue", "symbol", "timeframe")
                )
                coordinate_key = (*series_key, str(record["trading_date"]))
                if coordinate_key in all_coordinates:
                    raise ValueError(
                        f"duplicate series-date coordinate: {coordinate_key}"
                    )
                all_coordinates.add(coordinate_key)

                calendar = market.get(
                    (
                        str(record["market"]),
                        str(record["venue"]),
                        str(record["trading_date"]),
                    )
                )
                diagnostic = _calendar_diagnostic(
                    calendar, str(record["calendar_proof_id"]), market_meta
                )
                record["calendar_diagnostic"] = diagnostic
                calendar_status[diagnostic["status"]] += 1
                date_basis_counts[str(record["date_basis"])] += 1

                axis = tuple(
                    str(record[key])
                    for key in ("asset", "market", "venue", "timeframe")
                )
                state_coordinates[state] += 1
                state_series[state].add(series_key)
                axis_coordinates[(*axis, state)] += 1
                axis_series[(*axis, state)].add(series_key)
                if state in RECOLLECTABLE_STATES:
                    recollect_series.add(series_key)
                if state in MISSING_STATES:
                    output_handle.write(_canonical_line(record))

            stderr = process.stderr.read() if process.stderr is not None else ""
            return_code = process.wait()
            if return_code != 0:
                raise RuntimeError(
                    f"jq projection failed ({return_code}): {stderr.strip()}"
                )
            output_handle.flush()
            os.fsync(output_handle.fileno())
        os.replace(temporary, args.output)
        directory_fd = os.open(args.output.parent, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    except BaseException:
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        raise
    finally:
        temporary.unlink(missing_ok=True)

    if (
        meta is None
        or meta.get("schema_version") != 1
        or meta.get("scan_complete") is not True
    ):
        raise ValueError("series ledger must be a complete schema v1 reconciliation")

    missing_coordinates = sum(state_coordinates[state] for state in MISSING_STATES)
    recollect_coordinates = sum(
        state_coordinates[state] for state in RECOLLECTABLE_STATES
    )
    axes = []
    for key in sorted(axis_coordinates):
        asset, market_name, venue, timeframe, state = key
        axes.append(
            {
                "asset": asset,
                "market": market_name,
                "venue": venue,
                "timeframe": timeframe,
                "state": state,
                "coordinates": axis_coordinates[key],
                "series": len(axis_series[key]),
            }
        )

    manifest = {
        "schema_version": 1,
        "kind": "n1_series_date_missing_map",
        "baseline": {
            "head": args.baseline_head,
            "n0_report_ref": str(args.n0_report),
            "n0_report_sha256": _sha256(args.n0_report),
            "full_rescan_performed": False,
        },
        "sources": {
            "series_ledger": {
                "ref": args.series_ledger_ref or str(args.series_ledger),
                "sha256": _sha256(args.series_ledger),
                **meta,
            },
            "market_ledger": {
                "ref": args.market_ledger_ref or str(args.market_ledger),
                "sha256": _safe_sha256(args.market_ledger),
                **market_meta,
            },
            "nxt_roster": {
                "ref": str(args.nxt_roster),
                "sha256": _sha256(args.nxt_roster),
            },
            "kr_master": {
                "ref": str(args.kr_master),
                "sha256": _sha256(args.kr_master),
            },
        },
        "selection": {
            "expected_only": False,
            "date_basis_values": ["legacy_expected", "observed_received"],
            "included_states": sorted(MISSING_STATES),
            "recollectable_states": sorted(RECOLLECTABLE_STATES),
            "terminal_is_recollectable": False,
        },
        "counts": {
            "all_expected_coordinates": sum(state_coordinates.values()),
            "missing_coordinates": missing_coordinates,
            "missing_series": len(
                set().union(*(state_series[state] for state in MISSING_STATES))
            ),
            "recollectable_coordinates": recollect_coordinates,
            "recollectable_series": len(recollect_series),
            "by_state": {
                state: {
                    "coordinates": state_coordinates[state],
                    "series": len(state_series[state]),
                }
                for state in sorted(ALL_STATES)
            },
            "by_axis_state": axes,
        },
        "date_basis": dict(sorted(date_basis_counts.items())),
        "calendar_diagnostics": {
            "by_status": dict(sorted(calendar_status.items())),
            "market_ledger_read_error": market_meta.get("read_error"),
            "gates_planning": False,
        },
        "unknown_date_ranges": {
            "series_without_date_input": len(undated_series),
            "examples": sorted(
                undated_series,
                key=lambda row: tuple(str(row[k]) for k in ("asset", "market", "venue", "symbol", "timeframe")),
            )[:20],
        },
        "nxt_empty_daily_stasis": nxt,
        "artifact": {
            "ref": args.output_ref or str(args.output),
            "format": "canonical-jsonl-one-coordinate-per-line",
            "sha256": _sha256(args.output),
            "lines": missing_coordinates,
        },
    }
    _write_atomic(args.manifest, [_canonical_line(manifest)])
    return manifest


def _inside(path: Path, parent: Path) -> bool:
    try:
        path.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _build_scoped(args: argparse.Namespace) -> dict[str, Any]:
    if args.series_root is None or args.series_reader is None or args.scope is None:
        raise ValueError("scoped mode requires --series-root, --series-reader, and --scope")
    if args.series_ledger is not None:
        raise ValueError("scoped mode does not accept --series-ledger")
    if not 0 < args.max_scope_bytes <= 1024 * 1024:
        raise ValueError("scope byte cap must be within 1 MiB")
    if not 0 < args.max_market_bytes <= 16 * 1024 * 1024:
        raise ValueError("market byte cap must be within 16 MiB")
    if not 0 < args.max_scope_coordinates <= 1000:
        raise ValueError("scope coordinate cap must be within 1000")
    if not 0 < args.max_coordinate_bytes <= 8 * 1024 * 1024:
        raise ValueError("coordinate byte cap must be within 8 MiB")
    root = args.series_root.resolve(strict=True)
    visible = _collection_filter(args.data_root or root)
    reader = args.series_reader.resolve(strict=True)
    if not reader.is_file() or not os.access(reader, os.X_OK):
        raise ValueError("series reader must be an executable regular file")
    for destination in (args.output, args.manifest):
        if _inside(destination, root):
            raise ValueError("scoped outputs must not alias or nest the series root")
    if args.output.resolve() == args.manifest.resolve():
        raise ValueError("output and manifest paths must differ")

    scope_sha = _sha256(args.scope)
    market_sha = _safe_sha256(args.market_ledger)
    reader_sha = _sha256(reader)
    scope = _load_json_bounded(args.scope, args.max_scope_bytes)
    coordinates = scope.get("coordinates")
    if (
        not isinstance(coordinates, list)
        or scope.get("coordinate_count") != len(coordinates)
        or len(coordinates) > args.max_scope_coordinates
    ):
        raise ValueError("scope coordinate count/cap mismatch")
    selected: dict[tuple[str, ...], dict[str, Any]] = {}
    by_store: dict[str, set[str]] = defaultdict(set)
    ordered_keys: list[tuple[str, ...]] = []
    for coordinate in coordinates:
        identity = tuple(str(value) for value in coordinate["identity"])
        original = coordinate["original"]
        expected = tuple(
            str(original[key])
            for key in (
                "asset",
                "market",
                "venue",
                "symbol",
                "timeframe",
                "trading_date",
            )
        )
        if len(identity) != 6 or identity != expected or identity in selected:
            raise ValueError(f"scope identity mismatch/duplicate: {identity}")
        store_ref = str(original["store_ref"])
        if identity[-1] in by_store[store_ref]:
            raise ValueError(f"scope duplicate store_ref/date: {store_ref}/{identity[-1]}")
        by_store[store_ref].add(identity[-1])
        selected[identity] = original
        ordered_keys.append(identity)
    if len(by_store) > 100_000:
        raise ValueError("scope series count exceeds M2 cap")

    market, market_meta = _market_index(args.market_ledger, args.max_market_bytes)
    command = [
        str(reader),
        "--data-root",
        str(root),
        "--scope",
        str(args.scope.resolve(strict=True)),
        "--max-scope-bytes",
        str(args.max_scope_bytes),
        "--max-input-bytes",
        str(1024 * 1024 * 1024),
        "--max-series",
        "100000",
        "--max-date-entries",
        "2000000",
        "--max-coordinate-bytes",
        str(args.max_coordinate_bytes),
    ]
    current: dict[tuple[str, ...], dict[str, Any]] = {}
    seen_series: set[str] = set()
    reader_summary: dict[str, Any] | None = None
    process = subprocess.Popen(
        command,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    assert process.stdout is not None
    try:
        for line in process.stdout:
            if len(line.encode("utf-8")) > args.max_coordinate_bytes + 4096:
                raise ValueError("logical reader record exceeds coordinate cap")
            record = json.loads(line)
            if record.get("record_type") == "summary":
                if reader_summary is not None:
                    raise ValueError("logical reader emitted duplicate summary")
                reader_summary = record
                continue
            if record.get("record_type") != "series":
                raise ValueError("logical reader record type")
            series = record["series"]
            store_ref = str(series["store_ref"])
            if store_ref not in by_store or store_ref in seen_series:
                raise ValueError(f"logical reader unexpected/duplicate series: {store_ref}")
            requested_dates = {str(value) for value in record["requested_dates"]}
            if requested_dates != by_store[store_ref]:
                raise ValueError(f"logical reader requested-date binding: {store_ref}")
            seen_series.add(store_ref)
            prefix = tuple(
                str(series[key])
                for key in ("asset", "market", "venue", "symbol", "timeframe")
            )
            selected_dates: set[str] = set()
            for date in series["dates"]:
                trading_date = str(date["trading_date"])
                if trading_date not in requested_dates:
                    continue
                identity = (*prefix, trading_date)
                if identity not in selected or identity in current:
                    raise ValueError(f"logical reader identity/duplicate: {identity}")
                current[identity] = date
                selected_dates.add(trading_date)
            if not selected_dates.issubset(requested_dates):
                raise ValueError(f"logical reader selected-date mismatch: {store_ref}")
        stderr = process.stderr.read() if process.stderr is not None else ""
        return_code = process.wait()
        if return_code != 0:
            raise RuntimeError(
                f"logical reader failed ({return_code}): {stderr.strip()}"
            )
    except BaseException:
        if process.poll() is None:
            process.kill()
            process.wait()
        raise
    if reader_summary is None:
        raise ValueError("logical reader summary missing")
    snapshot = reader_summary["snapshot"]
    if (
        reader_summary.get("scope_coordinate_count") != len(coordinates)
        or reader_summary.get("scope_series_count") != len(by_store)
        or reader_summary.get("emitted_series") != len(seen_series)
        or snapshot.get("selected_series") != len(seen_series)
    ):
        raise ValueError("logical reader count mismatch")
    expected_missing = sorted(set(by_store) - seen_series)
    if snapshot.get("missing_store_refs") != expected_missing:
        raise ValueError("logical reader missing-store_ref mismatch")

    states: Counter[str] = Counter()
    present = 0
    absent = 0
    outside_window = 0
    calendar_match = 0
    calendar_mismatch = 0
    calendar_absent = 0
    output_rows: list[dict[str, Any]] = []
    header = snapshot["header"]
    for identity in ordered_keys:
        original = selected[identity]
        if not visible(original):
            continue
        date = current.get(identity)
        calendar = market.get((identity[1], identity[2], identity[5]))
        outside = not (str(header["window_start"]) <= identity[5] <= str(header["window_end"]))
        if outside:
            outside_window += 1
        if date is None:
            absent += 1
            classification = "outside_snapshot_unresolved" if outside else "ledger_absent"
        else:
            present += 1
            state = str(date["state"])
            if state not in ALL_STATES:
                raise ValueError(f"unknown series-date state: {state}")
            states[state] += 1
            classification = {
                "complete": "ledger_complete_evidence_chain_unverified",
                "no_trade": "ledger_no_trade_evidence_chain_unverified",
                "partial": "recollect_candidate",
                "retry": "recollect_candidate",
                "terminal": "terminal_evidence_only",
            }[state]
        if calendar is None:
            calendar_absent += 1
            proof_matches = False
        elif date is None:
            proof_matches = False
        elif (
            date is not None
            and str(date["calendar_proof_id"]).strip()
            and not str(date["calendar_proof_id"]).startswith("unavailable:")
            and str(date["calendar_proof_id"]) == calendar[1]
        ):
            calendar_match += 1
            proof_matches = True
        else:
            calendar_mismatch += 1
            proof_matches = False
        blockers = [
            "direct_provider_row_or_no_trade_not_joined",
            "csv_v2_source_proof_hash_not_joined",
            "wal_commit_and_projection_not_joined",
        ]
        if date is None:
            blockers.insert(0, "logical_coordinate_absent")
        elif str(date["state"]) not in {"complete", "no_trade"}:
            blockers.insert(0, f"logical_state_{date['state']}")
        if not proof_matches:
            blockers.insert(0, "calendar_proof_not_bound")
        output_rows.append(
            {
                "identity": list(identity),
                "store_ref": str(original["store_ref"]),
                "original": original,
                "current": date,
                "present": date is not None,
                "snapshot_scope": "outside_window" if outside else "inside_window",
                "calendar": None
                if calendar is None
                else {"state": calendar[0], "proof_id": calendar[1]},
                "calendar_proof_matches": proof_matches,
                "classification": classification,
                "coverage_certified": False,
                "coverage_blockers": blockers,
            }
        )

    _write_atomic(args.output, (_canonical_line(row) for row in output_rows))
    summary = {
        "coordinates": len(output_rows),
        "series": len({row["store_ref"] for row in output_rows}),
        "excluded_coordinates": len(coordinates) - len(output_rows),
        "present": present,
        "absent": absent,
        "outside_window": outside_window,
        "states": dict(sorted(states.items())),
        "calendar_proof_match": calendar_match,
        "calendar_proof_mismatch": calendar_mismatch,
        "calendar_absent": calendar_absent,
        "coverage_certified": 0,
    }
    manifest = {
        "schema_version": 1,
        "kind": "n1_b3_scoped_offline_classification",
        "baseline_head": args.baseline_head,
        "bounded": {
            "scope_bytes": args.max_scope_bytes,
            "market_bytes": args.max_market_bytes,
            "scope_coordinates": args.max_scope_coordinates,
            "coordinate_bytes": args.max_coordinate_bytes,
            "logical_reader_argv": command,
        },
        "sources": {
            "scope": {"ref": str(args.scope), "sha256": scope_sha},
            "market_ledger": {
                "ref": args.market_ledger_ref or str(args.market_ledger),
                "sha256": market_sha,
                **market_meta,
            },
            "series_snapshot": snapshot,
            "series_reader": {"path": str(reader), "sha256": reader_sha},
        },
        "summary": summary,
        "artifact": {
            "ref": args.output_ref or str(args.output),
            "format": "canonical-jsonl-one-preserved-coordinate-per-line",
            "sha256": _sha256(args.output),
            "lines": len(output_rows),
        },
        "limitations": [
            "classification is bound to supplied offline snapshots",
            "coverage remains false until provider/no-trade, CSV-v2 integrity, and WAL evidence are joined",
            "no provider, broker, registration, retry, or operating-data mutation is performed",
        ],
    }
    if _sha256(args.scope) != scope_sha or _safe_sha256(args.market_ledger) != market_sha or _sha256(reader) != reader_sha:
        raise ValueError("scoped protected input changed during classification")
    _write_atomic(args.manifest, [_canonical_line(manifest)])
    return manifest


def main() -> int:
    args = _parser().parse_args()
    manifest = _build_scoped(args) if args.scope is not None else _build(args)
    print(json.dumps(manifest, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
