#!/usr/bin/env python3
"""Audit P4c E4 parity without mutating PostgreSQL or the candle store.

The SQL dump stores KIS minute labels as if KST wall-clock values were UTC,
while the canonical store uses real UTC epochs and LS end-of-minute labels.
Only a literal KST-to-UTC conversion followed by the approved +60 second label
shift may become exact. Price tolerances and inferred corporate-action ratios
are deliberately rejected: unresolved rows remain uncovered until authoritative
holiday/corporate-action evidence is supplied in an evidence JSON file.

The generated manifest records the normalized key and SHA-256 hashes of both
OHLCV payloads for every approved non-exact disposition. It is written only
when every dump row is covered by exact matching or an evidence-backed rule.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import subprocess
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from decimal import Decimal
from pathlib import Path
from typing import Iterable, Iterator
from zoneinfo import ZoneInfo


ROOT = Path(__file__).resolve().parents[1]
KST = ZoneInfo("Asia/Seoul")
DUMP_COLUMNS = 14
INDEX_SYMBOLS = {"0001": "001", "1001": "101", "2001": "301"}


@dataclass(frozen=True)
class CandleRow:
    market: str
    session: str
    symbol: str
    timeframe: str
    raw_ts: int
    open: Decimal
    high: Decimal
    low: Decimal
    close: Decimal
    volume: Decimal
    source: str
    is_final: bool

    @property
    def db_key(self) -> tuple[str, str, str, str, int]:
        return (self.market, self.session, self.symbol, self.timeframe, self.raw_ts)

    @property
    def ohlcv(self) -> tuple[Decimal, Decimal, Decimal, Decimal, Decimal]:
        return (self.open, self.high, self.low, self.close, self.volume)


def _arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--dump",
        type=Path,
        default=ROOT / "data/archive/postgres/market_candles-20260730.sql",
    )
    parser.add_argument("--store", type=Path, default=ROOT / "data/candle-store")
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--summary", type=Path)
    parser.add_argument("--manifest", type=Path)
    parser.add_argument("--include-live", action="store_true")
    parser.add_argument("--sample-limit", type=int, default=20)
    return parser.parse_args()


def _decimal_text(value: Decimal) -> str:
    normalized = value.normalize()
    text = format(normalized, "f")
    if "." in text:
        text = text.rstrip("0").rstrip(".")
    return text or "0"


def _content_material(row: CandleRow) -> str:
    return "\t".join(_decimal_text(value) for value in row.ohlcv)


def _content_hash(row: CandleRow) -> str:
    return hashlib.sha256(_content_material(row).encode("utf-8")).hexdigest()


def _parse_dump_timestamp(value: str) -> int:
    parsed = datetime.fromisoformat(value.replace(" ", "T"))
    if parsed.tzinfo is None:
        raise ValueError(f"dump timestamp lacks zone: {value}")
    return int(parsed.timestamp())


def _dump_rows(path: Path) -> list[CandleRow]:
    rows: list[CandleRow] = []
    in_copy = False
    with path.open("r", encoding="utf-8", newline="") as handle:
        for line_number, raw in enumerate(handle, 1):
            if not in_copy:
                if raw.startswith("COPY public.market_candles "):
                    in_copy = True
                continue
            if raw == "\\.\n" or raw == "\\.":
                break
            columns = raw.rstrip("\n").split("\t")
            if len(columns) != DUMP_COLUMNS:
                raise ValueError(f"invalid dump row at {line_number}: {len(columns)} columns")
            rows.append(
                CandleRow(
                    market=columns[0],
                    session=columns[1],
                    symbol=columns[2],
                    timeframe=columns[3],
                    raw_ts=_parse_dump_timestamp(columns[4]),
                    open=Decimal(columns[5]),
                    high=Decimal(columns[6]),
                    low=Decimal(columns[7]),
                    close=Decimal(columns[8]),
                    volume=Decimal(columns[9]),
                    source=columns[10],
                    is_final=columns[11] == "t",
                )
            )
    if len(rows) != 132_864:
        raise ValueError(f"unexpected dump row count: {len(rows)} (expected 132864)")
    return rows


def _live_rows() -> list[CandleRow]:
    query = (
        "SELECT market,session,symbol,timeframe,"
        "extract(epoch FROM ts)::bigint,open,high,low,close,volume,source,is_final "
        "FROM public.market_candles "
        "ORDER BY market,session,symbol,timeframe,ts"
    )
    command = [
        "docker",
        "compose",
        "exec",
        "-T",
        "postgres",
        "sh",
        "-lc",
        (
            'psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" '
            f"-AtF '|' -c \"{query}\""
        ),
    ]
    result = subprocess.run(
        command,
        cwd=ROOT,
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    rows: list[CandleRow] = []
    for line_number, raw in enumerate(result.stdout.splitlines(), 1):
        columns = raw.split("|")
        if len(columns) != 12:
            raise ValueError(f"invalid live row at {line_number}: {len(columns)} columns")
        rows.append(
            CandleRow(
                market=columns[0],
                session=columns[1],
                symbol=columns[2],
                timeframe=columns[3],
                raw_ts=int(columns[4]),
                open=Decimal(columns[5]),
                high=Decimal(columns[6]),
                low=Decimal(columns[7]),
                close=Decimal(columns[8]),
                volume=Decimal(columns[9]),
                source=columns[10],
                is_final=columns[11] == "t",
            )
        )
    return rows


def _store_path(root: Path, row: CandleRow) -> Path:
    if row.market == "krx":
        timeframe = "D" if row.timeframe == "1d" else row.timeframe
        return root / "equity" / "krx" / timeframe / f"{row.symbol}.csv"
    if row.market == "krx-index":
        symbol = INDEX_SYMBOLS.get(row.symbol)
        if symbol is None:
            raise ValueError(f"unsupported KRX index symbol: {row.symbol}")
        timeframe = "D" if row.timeframe == "1d" else row.timeframe
        return root / "index" / "krx" / timeframe / f"{symbol}.csv"
    raise ValueError(f"unsupported market: {row.market}")


def _store_rows(path: Path, template: CandleRow) -> dict[int, CandleRow]:
    if not path.exists():
        return {}
    rows: dict[int, CandleRow] = {}
    with path.open("r", encoding="utf-8", newline="") as handle:
        for line_number, columns in enumerate(csv.reader(handle), 1):
            if len(columns) not in (6, 10):
                raise ValueError(f"invalid store row at {path}:{line_number}")
            timestamp = int(columns[0])
            rows[timestamp] = CandleRow(
                market=template.market,
                session=template.session,
                symbol=template.symbol,
                timeframe=template.timeframe,
                raw_ts=timestamp,
                open=Decimal(columns[1]),
                high=Decimal(columns[2]),
                low=Decimal(columns[3]),
                close=Decimal(columns[4]),
                volume=Decimal(columns[5]),
                source="candle-store",
                is_final=True,
            )
    return rows


class StoreIndex:
    def __init__(self, root: Path) -> None:
        self.root = root
        self._cache: dict[Path, dict[int, CandleRow]] = {}

    def rows_for(self, row: CandleRow) -> dict[int, CandleRow]:
        path = _store_path(self.root, row)
        if path not in self._cache:
            self._cache[path] = _store_rows(path, row)
        return self._cache[path]


def _canonical_ts(
    row: CandleRow,
    *,
    plus_60: bool = False,
    minute_timestamps_are_true_utc: bool = False,
) -> int:
    timestamp = row.raw_ts
    if row.timeframe == "1m" and not minute_timestamps_are_true_utc:
        timestamp -= 9 * 60 * 60
    if row.timeframe == "1m" and plus_60:
        timestamp += 60
    return timestamp


def _trading_date(row: CandleRow, *, minute_timestamps_are_true_utc: bool = False) -> str:
    if row.timeframe == "1m":
        return (
            datetime.fromtimestamp(
                _canonical_ts(
                    row,
                    minute_timestamps_are_true_utc=minute_timestamps_are_true_utc,
                ),
                timezone.utc,
            )
            .astimezone(KST)
            .date()
            .isoformat()
        )
    return datetime.fromtimestamp(row.raw_ts, timezone.utc).date().isoformat()


def _load_evidence(path: Path | None) -> dict[str, object]:
    if path is None:
        return {"holidays": {}, "corporate_actions": {}}
    payload = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(payload, dict):
        raise ValueError("evidence must be a JSON object")
    return payload


def _holiday_dates(evidence: dict[str, object]) -> set[str]:
    holidays = evidence.get("holidays", {})
    if not isinstance(holidays, dict):
        raise ValueError("evidence.holidays must be an object")
    return set(holidays)


def _corporate_action_ref(row: CandleRow, evidence: dict[str, object], trading_date: str) -> str | None:
    actions = evidence.get("corporate_actions", {})
    if not isinstance(actions, dict):
        raise ValueError("evidence.corporate_actions must be an object")
    entries = actions.get(row.symbol, [])
    if not isinstance(entries, list):
        raise ValueError(f"evidence.corporate_actions.{row.symbol} must be an array")
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict):
            raise ValueError(f"corporate action entry must be an object: {row.symbol}[{index}]")
        affected_from = str(entry.get("affected_from") or "")
        affected_to = str(entry.get("affected_to") or "")
        timeframes = entry.get("timeframes", ["1d", "1m"])
        if not isinstance(timeframes, list):
            raise ValueError(f"corporate action timeframes must be an array: {row.symbol}[{index}]")
        if affected_from <= trading_date <= affected_to and row.timeframe in timeframes:
            return f"corporate_actions.{row.symbol}[{index}]"
    return None


def _gap_evidence(
    row: CandleRow,
    evidence: dict[str, object],
    direct_ts: int,
    local_time: str,
) -> tuple[str | None, int | None]:
    gaps = evidence.get("internal_gap_or_session_semantics", {})
    if not isinstance(gaps, dict):
        raise ValueError("evidence.internal_gap_or_session_semantics must be an object")
    canonical_key = "|".join(
        [row.market, row.session, row.symbol, row.timeframe, str(direct_ts)]
    )
    for name, rule in gaps.items():
        if not isinstance(rule, dict):
            raise ValueError(f"internal gap rule must be an object: {name}")
        keys = rule.get("keys")
        match = rule.get("match")
        selected = False
        if isinstance(keys, list) and canonical_key in keys:
            selected = True
        if isinstance(match, dict):
            expected = {
                "market": row.market,
                "session": row.session,
                "symbol": row.symbol,
                "timeframe": row.timeframe,
                "local_time": local_time,
            }
            selected = all(expected.get(str(key)) == str(value) for key, value in match.items())
        if selected:
            offset = int(rule.get("store_offset_seconds", 0))
            return f"internal_gap_or_session_semantics.{name}", direct_ts + offset
    return None, None


def _holiday_sequence(rows: list[CandleRow], date_value: str, symbol: str, timeframe: str) -> list[str]:
    selected = [
        row
        for row in rows
        if row.symbol == symbol and row.timeframe == timeframe and _trading_date(row) == date_value
    ]
    selected.sort(key=lambda row: row.raw_ts)
    return [
        "|".join(
            [
                datetime.fromtimestamp(_canonical_ts(row), timezone.utc)
                .astimezone(KST)
                .strftime("%H:%M:%S"),
                _content_material(row),
            ]
        )
        for row in selected
    ]


def _validate_holiday_evidence(rows: list[CandleRow], evidence: dict[str, object]) -> None:
    holidays = evidence.get("holidays", {})
    if not isinstance(holidays, dict):
        raise ValueError("evidence.holidays must be an object")
    for date_value, item in holidays.items():
        if not isinstance(item, dict):
            raise ValueError(f"holiday evidence must be an object: {date_value}")
        symbol = str(item.get("symbol") or "")
        timeframe = str(item.get("timeframe") or "")
        copy_of = str(item.get("copy_of") or "")
        expected_rows = int(item.get("expected_rows", -1))
        expected_hash = str(item.get("sequence_sha256") or "")
        observed = _holiday_sequence(rows, date_value, symbol, timeframe)
        source = _holiday_sequence(rows, copy_of, symbol, timeframe)
        observed_hash = hashlib.sha256("\n".join(observed).encode("utf-8")).hexdigest()
        if len(observed) != expected_rows:
            raise ValueError(
                f"holiday row count changed for {date_value}: {len(observed)} != {expected_rows}"
            )
        if observed != source:
            raise ValueError(f"holiday rows are not an exact stale copy: {date_value} != {copy_of}")
        if observed_hash != expected_hash:
            raise ValueError(
                f"holiday sequence hash changed for {date_value}: {observed_hash} != {expected_hash}"
            )


def _manifest_record(
    row: CandleRow,
    store_row: CandleRow | None,
    disposition: str,
    *,
    canonical_ts: int,
    evidence_ref: str | None = None,
    scope: str = "dump",
) -> dict[str, object]:
    record: dict[str, object] = {
        "type": "disposition",
        "scope": scope,
        "disposition": disposition,
        "key": {
            "market": row.market,
            "session": row.session,
            "symbol": row.symbol,
            "timeframe": row.timeframe,
            "ts": canonical_ts,
        },
        "dump_db_ts": row.raw_ts,
        "dump_content_sha256": _content_hash(row),
        "store_content_sha256": _content_hash(store_row) if store_row else None,
    }
    if evidence_ref:
        record["evidence_ref"] = evidence_ref
    return record


def _gate1(dump_rows: list[CandleRow], live_rows: list[CandleRow]) -> tuple[dict[str, object], list[dict[str, object]]]:
    def normalized_key(row: CandleRow, *, dump_side: bool) -> tuple[str, str, str, str, int]:
        timestamp = _canonical_ts(
            row,
            minute_timestamps_are_true_utc=not dump_side,
        )
        return (row.market, row.session, row.symbol, row.timeframe, timestamp)

    dump = {normalized_key(row, dump_side=True): row for row in dump_rows}
    live = {normalized_key(row, dump_side=False): row for row in live_rows}
    common = dump.keys() & live.keys()
    missing = sorted(dump.keys() - live.keys())
    extra = sorted(live.keys() - dump.keys())
    differing: list[dict[str, object]] = []
    differing_by_series: Counter[str] = Counter()
    source_only: Counter[str] = Counter()
    for key in sorted(common):
        left = dump[key]
        right = live[key]
        if left.ohlcv == right.ohlcv:
            if left.source != right.source or left.is_final != right.is_final:
                source_only["|".join(key[:4])] += 1
            continue
        differing.append(
            {
                "type": "disposition",
                "scope": "gate1_live_vs_dump",
                "disposition": "different_provider_snapshot",
                "key": {
                    "market": left.market,
                    "session": left.session,
                    "symbol": left.symbol,
                    "timeframe": left.timeframe,
                    "ts": key[4],
                },
                "dump_content_sha256": _content_hash(left),
                "live_content_sha256": _content_hash(right),
                "dump_source": left.source,
                "live_source": right.source,
            }
        )
        differing_by_series["|".join(key[:4])] += 1
    summary = {
        "dump_rows": len(dump_rows),
        "live_rows": len(live_rows),
        "common_keys": len(common),
        "missing_dump_keys": len(missing),
        "post_dump_live_keys": len(extra),
        "different_common_rows": len(differing),
        "different_by_series": dict(sorted(differing_by_series.items())),
        "different_samples": differing[:10],
        "noncanonical_field_disposition": {
            "rule": "source/is_final are not candle-store fields; OHLCV-identical rows drop those fields",
            "rows": sum(source_only.values()),
            "by_series": dict(sorted(source_only.items())),
        },
        "missing_samples": [list(item) for item in missing[:10]],
        "extra_samples": [list(item) for item in extra[:10]],
    }
    return summary, differing


def _classify(
    rows: Iterable[CandleRow],
    store: StoreIndex,
    evidence: dict[str, object],
    *,
    scope: str,
    sample_limit: int,
    minute_timestamps_are_true_utc: bool,
) -> tuple[dict[str, object], list[dict[str, object]]]:
    holiday_dates = _holiday_dates(evidence)
    counts: Counter[str] = Counter()
    counts_by_symbol: dict[str, Counter[str]] = defaultdict(Counter)
    counts_by_date: dict[str, Counter[str]] = defaultdict(Counter)
    counts_by_local_time: dict[str, Counter[str]] = defaultdict(Counter)
    close_ratio_bins: dict[str, Counter[str]] = defaultdict(Counter)
    close_ratio_date_ranges: dict[str, dict[str, list[str]]] = defaultdict(dict)
    samples: dict[str, list[dict[str, object]]] = defaultdict(list)
    manifest: list[dict[str, object]] = []
    uncovered: list[dict[str, object]] = []
    evidence_counts: Counter[str] = Counter()

    for row in rows:
        stored = store.rows_for(row)
        direct_ts = _canonical_ts(
            row,
            minute_timestamps_are_true_utc=minute_timestamps_are_true_utc,
        )
        shifted_ts = _canonical_ts(
            row,
            plus_60=True,
            minute_timestamps_are_true_utc=minute_timestamps_are_true_utc,
        )
        direct = stored.get(direct_ts)
        shifted = stored.get(shifted_ts) if row.timeframe == "1m" else direct
        trading_date = _trading_date(
            row,
            minute_timestamps_are_true_utc=minute_timestamps_are_true_utc,
        )
        local_time = (
            datetime.fromtimestamp(direct_ts, timezone.utc).astimezone(KST).strftime("%H:%M:%S")
            if row.timeframe == "1m"
            else "daily"
        )

        if direct is not None and direct.ohlcv == row.ohlcv:
            counts["exact"] += 1
            counts_by_symbol["exact"][row.symbol] += 1
            counts_by_date["exact"][trading_date] += 1
            counts_by_local_time["exact"][local_time] += 1
            continue
        if row.timeframe == "1m" and shifted is not None and shifted.ohlcv == row.ohlcv:
            counts["1m_label_plus_60"] += 1
            counts_by_symbol["1m_label_plus_60"][row.symbol] += 1
            counts_by_date["1m_label_plus_60"][trading_date] += 1
            counts_by_local_time["1m_label_plus_60"][local_time] += 1
            continue

        gap_ref, gap_store_ts = _gap_evidence(row, evidence, direct_ts, local_time)
        gap_store = stored.get(gap_store_ts) if gap_store_ts is not None else None
        preferred = gap_store if gap_ref else (shifted if shifted is not None else direct)
        canonical_ts = gap_store_ts if gap_ref and gap_store_ts is not None else (
            shifted_ts if shifted is not None else direct_ts
        )
        if preferred is not None and row.close != 0:
            ratio = preferred.close / row.close
            ratio_bin = f"{ratio:.4f}"
            series = "|".join([row.symbol, row.timeframe])
            close_ratio_bins[series][ratio_bin] += 1
            date_range = close_ratio_date_ranges[series].setdefault(
                ratio_bin,
                [trading_date, trading_date],
            )
            date_range[0] = min(date_range[0], trading_date)
            date_range[1] = max(date_range[1], trading_date)
        evidence_ref: str | None = None
        disposition: str | None = None

        corporate_ref = _corporate_action_ref(row, evidence, trading_date)
        if trading_date in holiday_dates:
            disposition = "reject_nontrading_stale_copy"
            evidence_ref = f"holidays.{trading_date}"
        elif corporate_ref:
            disposition = "corporate_action_adjusted_snapshot"
            evidence_ref = corporate_ref
        elif gap_ref:
            disposition = "internal_gap_or_session_semantics"
            evidence_ref = gap_ref
        elif preferred is not None:
            disposition = "different_provider_snapshot"
        else:
            disposition = None

        if disposition is None:
            counts["uncovered"] += 1
            counts_by_symbol["uncovered"][row.symbol] += 1
            counts_by_date["uncovered"][trading_date] += 1
            counts_by_local_time["uncovered"][local_time] += 1
            item = {
                "key": list(row.db_key),
                "canonical_ts": canonical_ts,
                "trading_date": trading_date,
                "dump_content_sha256": _content_hash(row),
            }
            uncovered.append(item)
            if len(samples["uncovered"]) < sample_limit:
                samples["uncovered"].append(item)
            continue

        counts[disposition] += 1
        if evidence_ref:
            evidence_counts[evidence_ref] += 1
        counts_by_symbol[disposition][row.symbol] += 1
        counts_by_date[disposition][trading_date] += 1
        counts_by_local_time[disposition][local_time] += 1
        record = _manifest_record(
            row,
            preferred,
            disposition,
            canonical_ts=canonical_ts,
            evidence_ref=evidence_ref,
            scope=scope,
        )
        manifest.append(record)
        if len(samples[disposition]) < sample_limit:
            samples[disposition].append(record)

    summary: dict[str, object] = {
        "scope": scope,
        "rows": sum(counts.values()),
        "counts": dict(sorted(counts.items())),
        "counts_by_symbol": {
            disposition: dict(sorted(values.items()))
            for disposition, values in sorted(counts_by_symbol.items())
        },
        "counts_by_date": {
            disposition: dict(sorted(values.items()))
            for disposition, values in sorted(counts_by_date.items())
        },
        "counts_by_local_time": {
            disposition: dict(sorted(values.items()))
            for disposition, values in sorted(counts_by_local_time.items())
        },
        "close_ratio_bins": {
            series: dict(values.most_common(12))
            for series, values in sorted(close_ratio_bins.items())
        },
        "close_ratio_date_ranges": {
            series: dict(sorted(values.items()))
            for series, values in sorted(close_ratio_date_ranges.items())
        },
        "samples": dict(sorted(samples.items())),
        "uncovered_rows": len(uncovered),
        "evidence_counts": dict(sorted(evidence_counts.items())),
    }
    if scope == "dump":
        for section in ("holidays", "internal_gap_or_session_semantics"):
            rules = evidence.get(section, {})
            if not isinstance(rules, dict):
                continue
            for name, rule in rules.items():
                if not isinstance(rule, dict) or "expected_disposition_rows" not in rule:
                    continue
                reference = f"{section}.{name}"
                expected = int(rule["expected_disposition_rows"])
                if evidence_counts[reference] != expected:
                    raise ValueError(
                        f"evidence selector changed for {reference}: "
                        f"{evidence_counts[reference]} != {expected}"
                    )
        corporate_actions = evidence.get("corporate_actions", {})
        if isinstance(corporate_actions, dict):
            for symbol, actions in corporate_actions.items():
                if not isinstance(actions, list):
                    continue
                for index, rule in enumerate(actions):
                    if not isinstance(rule, dict) or "expected_disposition_rows" not in rule:
                        continue
                    reference = f"corporate_actions.{symbol}[{index}]"
                    expected = int(rule["expected_disposition_rows"])
                    if evidence_counts[reference] != expected:
                        raise ValueError(
                            f"evidence selector changed for {reference}: "
                            f"{evidence_counts[reference]} != {expected}"
                        )
    return summary, manifest


def _atomic_json(path: Path, payload: dict[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    temporary.replace(path)


def _atomic_jsonl(path: Path, records: Iterator[dict[str, object]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    with temporary.open("w", encoding="utf-8") as handle:
        for record in records:
            handle.write(json.dumps(record, ensure_ascii=False, sort_keys=True, separators=(",", ":")))
            handle.write("\n")
    temporary.replace(path)


def main() -> int:
    args = _arguments()
    dump_rows = _dump_rows(args.dump.resolve())
    evidence = _load_evidence(args.evidence.resolve() if args.evidence else None)
    _validate_holiday_evidence(dump_rows, evidence)
    store = StoreIndex(args.store.resolve())
    dump_summary, dump_manifest = _classify(
        dump_rows,
        store,
        evidence,
        scope="dump",
        sample_limit=max(0, args.sample_limit),
        minute_timestamps_are_true_utc=False,
    )
    summary: dict[str, object] = {
        "schema_version": 1,
        "dump_path": args.dump.resolve().relative_to(ROOT).as_posix(),
        "dump_sha256": hashlib.sha256(args.dump.resolve().read_bytes()).hexdigest(),
        "evidence_path": (
            args.evidence.resolve().relative_to(ROOT).as_posix() if args.evidence else None
        ),
        "evidence_sha256": (
            hashlib.sha256(args.evidence.resolve().read_bytes()).hexdigest()
            if args.evidence
            else None
        ),
        "gate2_dump_to_store": dump_summary,
    }
    gate1_records: list[dict[str, object]] = []
    if args.include_live:
        live_rows = _live_rows()
        gate1_summary, gate1_records = _gate1(dump_rows, live_rows)
        summary["gate1_live_to_dump"] = gate1_summary
        dump_keys = {
            (
                row.market,
                row.session,
                row.symbol,
                row.timeframe,
                _canonical_ts(row),
            )
            for row in dump_rows
        }
        live_extra = [
            row
            for row in live_rows
            if (row.market, row.session, row.symbol, row.timeframe, row.raw_ts) not in dump_keys
        ]
        extra_summary, _extra_manifest = _classify(
            live_extra,
            store,
            evidence,
            scope="live_post_dump",
            sample_limit=max(0, args.sample_limit),
            minute_timestamps_are_true_utc=True,
        )
        summary["gate2_live_post_dump_to_store"] = extra_summary

    uncovered = int(dump_summary["uncovered_rows"])
    if args.summary:
        _atomic_json(args.summary.resolve(), summary)
    else:
        json.dump(summary, sys.stdout, ensure_ascii=False, indent=2)
        sys.stdout.write("\n")

    if args.manifest:
        if uncovered:
            print(f"manifest refused: {uncovered} dump rows remain uncovered", file=sys.stderr)
            return 2
        metadata = {
            "type": "metadata",
            "schema_version": 1,
            "owner": "P4c-E4-DISP-20260902",
            "dump_rows": len(dump_rows),
            "dump_sha256": summary["dump_sha256"],
            "evidence_path": summary["evidence_path"],
            "evidence_sha256": summary["evidence_sha256"],
            "counts": dump_summary["counts"],
        }
        _atomic_jsonl(args.manifest.resolve(), iter([metadata, *gate1_records, *dump_manifest]))
    return 0 if uncovered == 0 else 2


if __name__ == "__main__":
    raise SystemExit(main())
