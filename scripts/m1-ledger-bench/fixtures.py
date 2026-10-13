"""Bounded deterministic fixtures and a streaming ledger inventory.

The synthetic records exercise the schema and byte shape only.  They are not
provider evidence and must never be copied into a production data root.
"""

from __future__ import annotations

import hashlib
import json
import math
import resource
from collections import Counter
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import date, timedelta
from pathlib import Path
from typing import BinaryIO

DATES = [
    "20260817", "20260818", "20260819", "20260820", "20260821", "20260824",
    "20260825", "20260826", "20260827", "20260828", "20260831", "20260901",
]
SUMMARY_MULTIPLICITY = ((4, 28_393), (20, 22_712), (30, 2_942), (31, 2_736), (3_942, 1))
SUMMARY_STATES = (("retry", 232_703), ("complete", 227_024), ("partial", 283_209), ("terminal", 1_894))
MAX_RECORD_BYTES = 8 * 1024 * 1024
MAX_METADATA_BYTES = 64 * 1024
MAX_INPUT_BYTES = 600_000_000
MAX_SERIES = 100_000
MAX_DATES = 1_000_000


class FixtureError(ValueError):
    pass


def sha_text(value: str) -> str:
    return hashlib.sha256(value.encode("ascii")).hexdigest()


def hash_file(path: Path, chunk: int = 64 * 1024) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while block := handle.read(chunk):
            digest.update(block)
    return digest.hexdigest()


def percentile(values: list[int], fraction: float) -> int | None:
    if not values:
        return None
    values = sorted(values)
    return values[math.ceil(fraction * len(values)) - 1]


def eligibility() -> dict[str, object]:
    return {
        "listing_start_date": "20260817",
        "listing_start_proof": "synthetic",
        "listing_end_date": None,
        "listing_end_proof": "synthetic",
        "eligibility_start_date": "20260817",
        "eligibility_start_proof": "synthetic",
        "eligibility_end_date": None,
        "eligibility_end_proof": "synthetic",
    }


def date_entry(index: int, day: str, state: str = "partial") -> dict[str, object]:
    return {
        "trading_date": day,
        "state": state,
        "expected": True,
        "attempt_count": index % 3,
        "next_retry_at": None,
        "last_error_class": None,
        "proof_id": sha_text(f"m1-proof:{index}:{day}"),
        "request_hash": sha_text(f"m1-request:{index}"),
        "calendar_proof_id": sha_text(f"m1-calendar:{day}"),
        "observed_rows": 1,
        "observed_rows_hash": sha_text(f"m1-row:{index}:{day}"),
        "proof_kind": "legacy_unattributed",
    }


def series_record(index: int, days: list[str] | None = None, states: list[str] | None = None) -> dict[str, object]:
    symbol = f"M1S{index:08d}"
    chosen = days if days is not None else DATES
    if states is None:
        states = ["partial"] * len(chosen)
    return {
        "asset": "equity_kr",
        "market": "kr",
        "venue": "krx",
        "symbol": symbol,
        "timeframe": "D",
        "eligibility": eligibility(),
        "store_ref": f"candle-store/krx/D/{symbol}.csv",
        "dates": [date_entry(index * 4_000 + slot, day, states[slot]) for slot, day in enumerate(chosen)],
    }


def _record_bytes(record: dict[str, object]) -> bytes:
    body = json.dumps(record, ensure_ascii=True, indent=2)
    return ("\n".join("    " + line for line in body.splitlines())).encode("ascii")


def _header() -> bytes:
    return (
        b'{\n  "schema_version": 1,\n'
        b'  "reconciled_at": "2026-09-01T00:00:00+00:00",\n'
        b'  "window_start": "20260802",\n'
        b'  "window_end": "20260901",\n'
        b'  "scan_complete": true,\n'
        b'  "series": [\n'
    )


def _footer(series_count: int, date_count: int) -> bytes:
    stats = {
        "files_discovered": series_count,
        "series_scanned": series_count,
        "bytes_read": 0,
        "entries_written": date_count,
        "limits": {
            "max_series": 100_000,
            "max_bytes": 8_589_934_592,
            "max_entries": 1_000_000,
            "max_wall_seconds": 600,
        },
    }
    return b'\n  ],\n  "stats": ' + json.dumps(stats, separators=(",", ":")).encode("ascii") + b"\n}\n"


def generate_series_scale(path: Path, target: int, seed: int) -> dict[str, object]:
    if seed != 20_260_907:
        raise FixtureError("m1-a-v2 requires seed 20260907")
    if not 1_000_000 <= target <= 500_000_000:
        raise FixtureError("series-scale target outside fixed 1MB..500MB range")
    count = 0
    dates = 0
    with path.open("xb", buffering=64 * 1024) as handle:
        handle.write(_header())
        while handle.tell() < target or count < 2:
            if count:
                handle.write(b",\n")
            record = _record_bytes(series_record(count))
            if len(record) > MAX_RECORD_BYTES:
                raise FixtureError("series record cap exceeded")
            handle.write(record)
            count += 1
            dates += len(DATES)
            if count > MAX_SERIES or dates > MAX_DATES:
                raise FixtureError("fixture cardinality cap exceeded")
        handle.write(_footer(count, dates))
    return fixture_metadata(path, target, seed, "series-scale-v2", count, dates)


def summary_date_pool() -> list[str]:
    cursor = date(2011, 1, 3)
    pool: list[str] = []
    while len(pool) < 3_952:
        if cursor.weekday() < 5:
            pool.append(cursor.strftime("%Y%m%d"))
        cursor += timedelta(days=1)
    boundary = "20260904"
    if boundary in pool:
        pool.remove(boundary)
        while len(pool) < 3_952:
            if cursor.weekday() < 5 and cursor.strftime("%Y%m%d") != boundary:
                pool.append(cursor.strftime("%Y%m%d"))
            cursor += timedelta(days=1)
    pool = sorted(pool[:3_952] + [boundary])
    if len(pool) != 3_953 or len(set(pool)) != 3_953 or pool[0] != "20110103" or pool[-1] != boundary:
        raise FixtureError("summary date pool invariant failed")
    return pool


def _summary_state(global_index: int) -> str:
    offset = global_index
    for state, count in SUMMARY_STATES:
        if offset < count:
            return state
        offset -= count
    raise FixtureError("summary state index overflow")


def generate_summary_shape(path: Path, seed: int) -> dict[str, object]:
    if seed != 20_260_907:
        raise FixtureError("m1-a-v2 requires seed 20260907")
    pool = summary_date_pool()
    series_index = 0
    global_entry = 0
    with path.open("xb", buffering=64 * 1024) as handle:
        handle.write(_header())
        for date_count, series_count in SUMMARY_MULTIPLICITY:
            for _ in range(series_count):
                if series_index:
                    handle.write(b",\n")
                offset = global_entry % len(pool)
                days = sorted(pool[(offset + slot) % len(pool)] for slot in range(date_count))
                states = [_summary_state(global_entry + slot) for slot in range(date_count)]
                record = _record_bytes(series_record(series_index, days, states))
                if len(record) > MAX_RECORD_BYTES:
                    raise FixtureError("summary series record cap exceeded")
                handle.write(record)
                series_index += 1
                global_entry += date_count
                if handle.tell() > MAX_INPUT_BYTES:
                    raise FixtureError("fixture_size_cap")
        handle.write(_footer(series_index, global_entry))
    if series_index != 56_784 or global_entry != 744_830:
        raise FixtureError("summary S/D invariant failed")
    return fixture_metadata(path, None, seed, "summary-shape-v2", series_index, global_entry)


def fixture_metadata(path: Path, target: int | None, seed: int, shape: str, series: int, dates: int) -> dict[str, object]:
    usage = resource.getrusage(resource.RUSAGE_SELF)
    return {
        "path": str(path.resolve()),
        "bytes": path.stat().st_size,
        "sha256": hash_file(path),
        "series": series,
        "dates": dates,
        "target_bytes": target,
        "seed": seed,
        "shape": shape,
        "generator_maxrss_kib": usage.ru_maxrss,
        "record_cap_bytes": MAX_RECORD_BYTES,
        "synthetic_evidence": False,
        "source": "claude-v2-summary" if shape == "summary-shape-v2" else "schema-only-series-scale-v2",
        "target_coordinates": [
            "candle-store/krx/D/M1S00000000.csv",
            "candle-store/krx/D/M1S00000001.csv",
        ],
    }


class ByteReader:
    def __init__(self, handle: BinaryIO):
        self.handle = handle
        self.buffer = b""
        self.offset = 0
        self.position = 0

    def _fill(self) -> bool:
        if self.offset < len(self.buffer):
            return True
        self.buffer = self.handle.read(64 * 1024)
        self.offset = 0
        return bool(self.buffer)

    def get(self) -> int:
        if not self._fill():
            raise FixtureError(f"truncated JSON at byte {self.position}")
        value = self.buffer[self.offset]
        self.offset += 1
        self.position += 1
        return value

    def peek(self) -> int | None:
        if not self._fill():
            return None
        return self.buffer[self.offset]

    def whitespace(self) -> None:
        while self.peek() in (9, 10, 13, 32):
            self.get()


def _read_string(reader: ByteReader, cap: int = MAX_METADATA_BYTES) -> str:
    if reader.get() != ord('"'):
        raise FixtureError("expected JSON string")
    raw = bytearray(b'"')
    escaped = False
    while True:
        byte = reader.get()
        raw.append(byte)
        if len(raw) > cap:
            raise FixtureError("JSON string cap exceeded")
        if escaped:
            escaped = False
        elif byte == ord("\\"):
            escaped = True
        elif byte == ord('"'):
            break
        elif byte < 0x20:
            raise FixtureError("unescaped JSON control byte")
    try:
        return json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise FixtureError(f"invalid JSON string: {error}") from error


def _read_compound(reader: ByteReader, cap: int) -> bytes:
    opening = reader.get()
    if opening not in (ord("{"), ord("[")):
        raise FixtureError("expected compound JSON value")
    raw = bytearray((opening,))
    stack = [opening]
    in_string = False
    escaped = False
    while stack:
        byte = reader.get()
        raw.append(byte)
        if len(raw) > cap:
            raise FixtureError("JSON record cap exceeded")
        if in_string:
            if escaped:
                escaped = False
            elif byte == ord("\\"):
                escaped = True
            elif byte == ord('"'):
                in_string = False
            continue
        if byte == ord('"'):
            in_string = True
        elif byte in (ord("{"), ord("[")):
            stack.append(byte)
        elif byte in (ord("}"), ord("]")):
            expected = ord("{") if byte == ord("}") else ord("[")
            if stack[-1] != expected:
                raise FixtureError("mismatched JSON delimiter")
            stack.pop()
    return bytes(raw)


def _read_small_value(reader: ByteReader) -> object:
    reader.whitespace()
    byte = reader.peek()
    if byte in (ord("{"), ord("[")):
        raw = _read_compound(reader, MAX_METADATA_BYTES)
    elif byte == ord('"'):
        return _read_string(reader)
    else:
        raw_array = bytearray()
        while (byte := reader.peek()) is not None and byte not in (ord(","), ord("}"), 9, 10, 13, 32):
            raw_array.append(reader.get())
            if len(raw_array) > MAX_METADATA_BYTES:
                raise FixtureError("metadata cap exceeded")
        raw = bytes(raw_array)
    try:
        return json.loads(raw)
    except json.JSONDecodeError as error:
        raise FixtureError(f"invalid metadata JSON: {error}") from error


def _no_duplicate_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise FixtureError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def _decode_record(raw: bytes) -> dict[str, object]:
    try:
        value = json.loads(raw, object_pairs_hook=_no_duplicate_object)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise FixtureError(f"invalid series record: {error}") from error
    if not isinstance(value, dict):
        raise FixtureError("series entry is not an object")
    return value


@dataclass
class StreamedLedger:
    metadata: dict[str, object]
    records: Iterator[tuple[dict[str, object], int]]


def stream_ledger(path: Path, max_input: int = MAX_INPUT_BYTES, max_record: int = MAX_RECORD_BYTES) -> StreamedLedger:
    size = path.stat().st_size
    if size > max_input:
        raise FixtureError(f"input cap exceeded: {size} > {max_input}")
    handle = path.open("rb")
    reader = ByteReader(handle)
    metadata: dict[str, object] = {}

    def records() -> Iterator[tuple[dict[str, object], int]]:
        try:
            reader.whitespace()
            if reader.get() != ord("{"):
                raise FixtureError("ledger top level must be an object")
            seen: set[str] = set()
            found_series = False
            first_key = True
            while True:
                reader.whitespace()
                if reader.peek() == ord("}"):
                    reader.get()
                    break
                if not first_key:
                    if reader.get() != ord(","):
                        raise FixtureError("expected top-level comma")
                    reader.whitespace()
                first_key = False
                key = _read_string(reader)
                if key in seen:
                    raise FixtureError(f"duplicate top-level key: {key}")
                seen.add(key)
                reader.whitespace()
                if reader.get() != ord(":"):
                    raise FixtureError("expected top-level colon")
                reader.whitespace()
                if key != "series":
                    metadata[key] = _read_small_value(reader)
                    continue
                if found_series:
                    raise FixtureError("duplicate series array")
                found_series = True
                if reader.get() != ord("["):
                    raise FixtureError("series is not an array")
                first_record = True
                while True:
                    reader.whitespace()
                    if reader.peek() == ord("]"):
                        reader.get()
                        break
                    if not first_record:
                        if reader.get() != ord(","):
                            raise FixtureError("expected series comma")
                        reader.whitespace()
                    first_record = False
                    raw = _read_compound(reader, max_record)
                    yield _decode_record(raw), len(raw)
            reader.whitespace()
            if reader.peek() is not None:
                raise FixtureError("trailing content after ledger")
            if not found_series:
                raise FixtureError("missing series array")
            required = {"schema_version", "reconciled_at", "window_start", "window_end", "scan_complete", "stats"}
            missing = required - metadata.keys()
            if missing:
                raise FixtureError(f"missing top-level keys: {sorted(missing)}")
            if metadata["schema_version"] != 1:
                raise FixtureError("unknown ledger schema")
        finally:
            handle.close()

    return StreamedLedger(metadata=metadata, records=records())


def inventory(path: Path) -> dict[str, object]:
    streamed = stream_ledger(path)
    series_count = 0
    date_count = 0
    record_sizes: list[int] = []
    date_sizes: list[int] = []
    state_counts: Counter[str] = Counter()
    coordinates: set[str] = set()
    first_date: str | None = None
    last_date: str | None = None
    max_dates = 0
    for record, raw_size in streamed.records:
        series_count += 1
        if series_count > MAX_SERIES:
            raise FixtureError("series cap exceeded")
        required = {"asset", "market", "venue", "symbol", "timeframe", "eligibility", "store_ref", "dates"}
        if missing := required - record.keys():
            raise FixtureError(f"series keys missing: {sorted(missing)}")
        coordinate = record["store_ref"]
        if not isinstance(coordinate, str) or coordinate in coordinates:
            raise FixtureError("invalid or duplicate coordinate")
        coordinates.add(coordinate)
        dates = record["dates"]
        if not isinstance(dates, list):
            raise FixtureError("dates must be an array")
        local_dates: set[str] = set()
        for entry in dates:
            if not isinstance(entry, dict):
                raise FixtureError("date entry must be an object")
            day = entry.get("trading_date")
            state = entry.get("state")
            if not isinstance(day, str) or len(day) != 8 or not day.isdigit() or day in local_dates:
                raise FixtureError("invalid or duplicate trading_date")
            if not isinstance(state, str):
                raise FixtureError("invalid state")
            local_dates.add(day)
            state_counts[state] += 1
            compact = len(json.dumps(entry, sort_keys=True, separators=(",", ":")).encode("utf-8"))
            date_sizes.append(compact)
            first_date = day if first_date is None else min(first_date, day)
            last_date = day if last_date is None else max(last_date, day)
        date_count += len(dates)
        if date_count > MAX_DATES:
            raise FixtureError("date entry cap exceeded")
        max_dates = max(max_dates, len(dates))
        record_sizes.append(len(json.dumps(record, sort_keys=True, separators=(",", ":")).encode("utf-8")))
        if raw_size > MAX_RECORD_BYTES:
            raise FixtureError("record cap exceeded")
    stats = streamed.metadata["stats"]
    if not isinstance(stats, dict):
        raise FixtureError("stats must be an object")
    if stats.get("series_scanned") != series_count or stats.get("entries_written") != date_count:
        raise FixtureError("stats S/D mismatch")
    return {
        "path": str(path.resolve()),
        "bytes": path.stat().st_size,
        "sha256": hash_file(path),
        "series": series_count,
        "dates": date_count,
        "date_per_series_mean": date_count / series_count if series_count else None,
        "dates_per_series_max": max_dates,
        "first_date": first_date,
        "last_date": last_date,
        "states": dict(sorted(state_counts.items())),
        "compact_record_p50": percentile(record_sizes, 0.50),
        "compact_record_p90": percentile(record_sizes, 0.90),
        "compact_record_max": max(record_sizes, default=None),
        "compact_date_p50": percentile(date_sizes, 0.50),
        "streaming": True,
        "record_cap_bytes": MAX_RECORD_BYTES,
    }
