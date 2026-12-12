"""LEAN confirmed-history provider for the canonical candle store.

P4b makes this the only market-history reader used by the LEAN service. Files
are the headerless ``ts,o,h,l,c,v`` E1 contract; a missing/short range is
reported to the ingestion queue and raised, never replaced by a DB cache or a
broker chart call. Reusing LEAN's writable cache was rejected because it creates
a second history authority and hides partial coverage.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import logging
import math
import stat
from calendar import monthrange
from dataclasses import dataclass
from datetime import UTC, date, datetime, time, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import httpx
from kis_backtest.models.market_data import Bar, IndexBar

from .canonical_read import read_canonical_text
from .us_identity import (
    WARNING_HISTORICAL_LIFECYCLE_SELECTED,
    ResolveError,
    classify_row_for_record,
    detect_layout,
    record_identity_warnings,
    resolve_us_coordinate,
)

logger = logging.getLogger(__name__)

DAILY_TIMEFRAMES = {"D", "W", "M", "Y"}
KST = ZoneInfo("Asia/Seoul")
ET = ZoneInfo("America/New_York")
INDEX_SYMBOLS = {
    ("krx", "kospi"): "001",
    ("krx", "0001"): "001",
    ("krx", "kosdaq"): "301",
    ("krx", "1001"): "301",
    ("krx", "kospi200"): "101",
    ("krx", "2001"): "101",
    ("us", "spx"): "SPI@SPX",
    ("us", "comp"): "NAS@IXIC",
    ("us", "dji"): "DJI@DJI",
}


class CandleStoreError(RuntimeError):
    """Base error for checked historical reads."""


@dataclass
class CandleStoreRangeError(CandleStoreError):
    asset: str
    market: str
    symbol: str
    timeframe: str
    start_date: date
    end_date: date
    request_id: str | None = None
    # 코어 입구 판정이 결손 요청을 만들지 않은 사유(수집 대상 아님·휴지통·확인 불가).
    not_collected: str | None = None
    ingestion_state: str | None = None
    ingestion_error_class: str | None = None

    def __str__(self) -> str:
        request = f"; backfill={self.request_id}" if self.request_id else ""
        refused = f"; not_collected={self.not_collected}" if self.not_collected else ""
        return (
            f"candle-store range insufficient for "
            f"{self.asset}:{self.market}:{self.symbol}:{self.timeframe} "
            f"({self.start_date}..{self.end_date}){request}{refused}"
        )


class CandleStoreDataError(CandleStoreError):
    """Raised when a canonical file violates the six-column integrity contract."""


def _source_metadata(path):
    try:
        metadata = path.stat()
    except FileNotFoundError:
        return None
    except OSError as exc:
        raise CandleStoreDataError(f"candle-store stat failed: {path}: {exc}") from exc
    if not stat.S_ISREG(metadata.st_mode):
        raise CandleStoreDataError(f"candle-store is not a regular file: {path}")
    return metadata


def _safe_component(raw: str) -> str:
    value = raw.strip()
    if (
        not value
        or ".." in value
        or any(
            not (char.isascii() and (char.isalnum() or char in "-_@."))
            for char in value
        )
    ):
        raise CandleStoreDataError(f"unsafe candle-store component: {raw!r}")
    return value


def is_trashed(data_root: Path, market: str, symbol: str) -> bool:
    from .candle_trash import is_trashed as predicate
    try:
        return predicate(data_root, market, symbol)
    except ValueError as exc:
        raise CandleStoreDataError(str(exc)) from exc


def normalize_timeframe(raw: str) -> str:
    value = raw.strip()
    lowered = value.lower()
    return {
        "d": "D",
        "1d": "D",
        "w": "W",
        "1w": "W",
        "m": "M",
        "1mo": "M",
        "y": "Y",
        "1y": "Y",
    }.get(lowered, lowered)


def period_label_bounds(label, timeframe):
    """Calendar period named by a native/synthesized label; no completeness test."""
    period = normalize_timeframe(timeframe)
    if period == 'W':
        first = label - timedelta(days=label.weekday())
        return first, first + timedelta(days=6)
    if period == 'M':
        return label.replace(day=1), label.replace(day=monthrange(label.year, label.month)[1])
    if period == 'Y':
        return date(label.year,1,1), date(label.year,12,31)
    return label, label


def label_in_requested_window(label, start_date, end_date, *, timeframe):
    """Include W/M/Y periods overlapping the request; D retains date bounds."""
    first, last = period_label_bounds(label.date(), timeframe)
    return first <= end_date and last >= start_date


def map_index_symbol(market: str, raw: str) -> str:
    market_key = market.strip().lower()
    symbol_key = raw.strip().lower()
    return _safe_component(
        INDEX_SYMBOLS.get((market_key, symbol_key), raw.strip().upper())
    )


class HistoricalCandleStore:
    def __init__(
        self,
        data_root: Path,
        core_engine_url: str,
        *,
        timeout: float = 10.0,
        transport: httpx.AsyncBaseTransport | None = None,
    ) -> None:
        self.data_root = data_root
        self.root = data_root / "candle-store"
        self.core_engine_url = core_engine_url.rstrip("/")
        self.timeout = timeout
        self.transport = transport

    def latest_confirmed_end_date(self, symbols: list[str], interval: str, market: str = "kr", venue: str = "krx") -> str | None:
        """Last received row date of the selected physical axis; no finality or proof is consulted."""
        if market not in {"kr", "us"} or venue not in ({"us", "krx"} if market == "us" else {"krx", "nxt", "unified"}):
            raise ValueError("시장·거래소를 확인하세요")
        physical = "us" if market == "us" else venue
        timeframe = normalize_timeframe(interval)
        if timeframe not in DAILY_TIMEFRAMES or not symbols:
            return None
        layout = detect_layout(self.data_root) if market == "us" else None
        latest = []
        for symbol in symbols:
            symbol = symbol.strip().upper()
            valid = (len(symbol) == 6 and symbol.isascii() and symbol.isdigit() if market == "kr" else
                     1 <= len(symbol) <= 16 and symbol[0].isascii() and symbol[0].isalpha()
                     and all(c.isascii() and (c.isalnum() or c in ".-") for c in symbol) and ".." not in symbol)
            if not valid:
                raise ValueError("종목 코드를 확인하세요")
            if is_trashed(self.root.parent, market, symbol):
                return None
            security_key = None
            if layout is not None and layout.by_id:
                security_key = self._current_us_security_key(symbol)
                if security_key is None:
                    return None
            path = self._physical_path(physical, timeframe, symbol, security_key)
            if not path.is_file():
                return None
            lines = read_canonical_text(path).splitlines()
            if not lines:
                return None
            columns = lines[-1].split(",")
            if len(columns) not in (6, 10):
                raise CandleStoreDataError("봉 자료를 확인할 수 없습니다")
            try:
                found = datetime.fromtimestamp(int(columns[0]), UTC).date().isoformat()
            except (ValueError, OverflowError, OSError) as exc:
                raise CandleStoreDataError("봉 자료를 확인할 수 없습니다") from exc
            if timeframe != "D":
                # W/M/Y labels may be a period's first day. The date input needs
                # an actual final trading day, not that bucket label or a guessed weekday.
                bucket = date.fromisoformat(found)
                first = (bucket - timedelta(days=bucket.weekday()) if timeframe == "W" else
                         date(bucket.year, bucket.month, 1) if timeframe == "M" else date(bucket.year, 1, 1))
                last = (first + timedelta(days=6) if timeframe == "W" else
                        date(bucket.year, bucket.month, monthrange(bucket.year, bucket.month)[1]) if timeframe == "M" else date(bucket.year, 12, 31))
                daily_path = self._physical_path(physical, "D", symbol, security_key)
                if not daily_path.is_file():
                    return None
                found = None
                for line in reversed(read_canonical_text(daily_path).splitlines()):
                    columns = line.split(",")
                    if len(columns) not in (6, 10):
                        raise CandleStoreDataError("확정 봉 자료를 확인할 수 없습니다")
                    try:
                        day = datetime.fromtimestamp(int(columns[0]), UTC).date()
                    except (ValueError, OverflowError, OSError) as exc:
                        raise CandleStoreDataError("확정 봉 자료를 확인할 수 없습니다") from exc
                    if first <= day <= last:
                        found = day.isoformat()
                        break
                if found is None:
                    return None
            latest.append(found)
        return min(latest)

    def _physical_path(self, physical, timeframe, symbol, security_key):
        if security_key is None:
            return self.root / physical / timeframe / f"{symbol}.csv"
        return self.root / "us" / "by-id" / timeframe / f"{security_key}.csv"

    def _current_us_security_key(self, symbol):
        today = datetime.now(ET).date()
        try:
            resolved = resolve_us_coordinate(self.data_root, symbol, None, today, today)
        except ResolveError as exc:
            if exc.code.endswith(
                ("no_active_ticker_lifecycle", "prior_ticker_lifecycle_unregistered")
            ):
                return None
            raise CandleStoreDataError(str(exc)) from exc
        return resolved.security_key.as_str()

    def _resolve_us(self, symbol, start_date, end_date, *, record=True):
        try:
            resolved = resolve_us_coordinate(
                self.data_root, symbol, None, start_date, end_date
            )
        except ResolveError as exc:
            raise CandleStoreDataError(str(exc)) from exc
        if record:
            record_identity_warnings(resolved.warnings)
        return resolved

    def has_equity_period(self, market, symbol, period, *, start_date=None, end_date=None):
        if market.strip().lower() == "us":
            layout = detect_layout(self.data_root)
            if layout.by_id:
                today = datetime.now(ET).date()
                start = start_date or end_date or today
                try:
                    resolved = resolve_us_coordinate(
                        self.data_root, symbol, None, start, end_date or start
                    )
                except ResolveError as exc:
                    if exc.code.endswith(
                        ("no_active_ticker_lifecycle", "prior_ticker_lifecycle_unregistered")
                    ):
                        return False
                    raise CandleStoreDataError(str(exc)) from exc
                path = self.root / "us" / "by-id" / _safe_component(period) / f"{resolved.security_key.as_str()}.csv"
                metadata = _source_metadata(path)
                return metadata is not None and metadata.st_size > 0
        path = self.root / _safe_component(market) / _safe_component(period) / f"{_safe_component(symbol.upper())}.csv"
        metadata = _source_metadata(path)
        return metadata is not None and metadata.st_size > 0

    async def native_minute_labels(self, market, symbol, timeframe, *, start_date=None, end_date=None):
        """Canonical native label history; no range padding/ingestion for metadata."""
        market = market.strip().lower()
        symbol = _safe_component(symbol.upper().removeprefix('A') if market == 'krx' else symbol.upper())
        if start_date is None and end_date is None:
            today = datetime.now(ET).date()
            start_date, end_date = today, today
        elif start_date is None:
            start_date = end_date
        elif end_date is None:
            end_date = start_date
        rows = await self._fetch(asset='equity_us' if market == 'us' else 'equity_kr', market=market,
                                 symbol=symbol,timeframe=normalize_timeframe(timeframe),start_date=start_date,end_date=end_date,
                                 index=False,execution=True,label_history=True)
        zone = self._wall_zone(market,normalize_timeframe(timeframe))
        return [int(row.time.replace(tzinfo=zone).timestamp()) for row in rows]

    async def equity_minute_labels(self, market, day):
        from .equity_data import INPUTS, minute_labels
        profile = INPUTS[market]
        try:
            async with httpx.AsyncClient(timeout=self.timeout, transport=self.transport) as client:
                response = await client.get(f'{self.core_engine_url}/api/market-calendar', params=dict(
                    market=profile['market'], venue=profile['venue'], date=day.isoformat()))
                response.raise_for_status()
                return minute_labels(day, response.json(), market)
        except (httpx.HTTPError, ValueError, KeyError, TypeError) as exc:
            raise CandleStoreError('historical_data_unavailable: minute calendar unavailable') from exc

    async def fetch_equity(
        self,
        *,
        market: str,
        symbol: str,
        timeframe: str,
        start_date: date,
        end_date: date,
        execution: bool = False,
    ) -> list[Bar]:
        market = market.strip().lower()
        physical = normalize_timeframe(timeframe)
        normalized_symbol = _safe_component(
            symbol.strip().upper().removeprefix("A")
            if market == "krx"
            else symbol.strip().upper()
        )
        return await self._fetch(
            asset="equity_kr" if market == "krx" else "equity_us",
            market=market,
            symbol=normalized_symbol,
            timeframe=physical,
            start_date=start_date,
            end_date=end_date,
            index=False,
            execution=execution,
        )

    async def fetch_index(
        self,
        *,
        market: str,
        symbol: str,
        timeframe: str,
        start_date: date,
        end_date: date,
        execution: bool = False,
    ) -> list[IndexBar]:
        market = market.strip().lower()
        physical = normalize_timeframe(timeframe)
        mapped = map_index_symbol(market, symbol)
        from .preroll import current
        if market == 'us' and physical == 'Y':
            from .index_year import read_years
            try:
                rows = read_years(self.root / 'index' / 'us' / 'M' / f'{mapped}.csv')
            except FileNotFoundError as exc:
                raise CandleStoreRangeError("index_us", market, mapped, physical, start_date, end_date) from exc
            except ValueError as exc:
                raise CandleStoreDataError(str(exc)) from exc
            return [IndexBar(time=datetime.fromtimestamp(r['ts'], UTC).replace(tzinfo=None),
                             **dict(zip(('open', 'high', 'low', 'close', 'volume'), r['ohlcv'])))
                    for r in rows if (execution and current.get() is not None) or label_in_requested_window(
                        datetime.fromtimestamp(r['ts'], UTC), start_date, end_date,
                        timeframe=physical)]
        bars = await self._fetch(
            asset="index_kr" if market == "krx" else "index_us",
            market=market,
            symbol=mapped,
            timeframe=physical,
            start_date=start_date,
            end_date=end_date,
            index=True,
            execution=execution,
        )
        return [
            IndexBar(
                time=bar.time,
                open=bar.open,
                high=bar.high,
                low=bar.low,
                close=bar.close,
                volume=bar.volume,
            )
            for bar in bars
        ]

    async def _fetch(
        self,
        *,
        asset: str,
        market: str,
        symbol: str,
        timeframe: str,
        start_date: date,
        end_date: date,
        index: bool,
        execution: bool = False,
        label_history: bool = False,
    ) -> list[Bar]:
        if start_date > end_date:
            raise CandleStoreDataError("candle-store start_date is after end_date")
        market = _safe_component(market)
        timeframe = _safe_component(timeframe)
        symbol = _safe_component(symbol)
        if not index and is_trashed(self.root.parent, "us" if market == "us" else "kr", symbol):
            raise CandleStoreRangeError(asset, market, symbol, timeframe, start_date, end_date, not_collected="휴지통")
        resolved = None
        if not index and market == "us" and detect_layout(self.data_root).by_id:
            resolved = self._resolve_us(
                symbol, start_date, end_date, record=not label_history
            )
        security_key = None if resolved is None else resolved.security_key.as_str()
        if index:
            path = self.root
            path = path / "index"
            path = path / market / timeframe / f"{symbol}.csv"
        else:
            path = self._physical_path(market, timeframe, symbol, security_key)
        metadata = _source_metadata(path)
        if metadata is None or metadata.st_size == 0:
            if resolved is not None and WARNING_HISTORICAL_LIFECYCLE_SELECTED in resolved.warnings:
                raise CandleStoreDataError("historical_data_unavailable: ticker_lifecycle_unproven")
            if label_history:
                return []
            await self._raise_range(
                asset, market, symbol, timeframe, start_date, end_date,
                physical_id=security_key,
                identity_map_revision=None if resolved is None else resolved.identity_map_revision,
            )

        zone = self._wall_zone(market, timeframe)
        from .preroll import current as preroll
        preroll_active = preroll.get() is not None
        bars: list[Bar] = []
        previous_ts: int | None = None
        try:
            lines = read_canonical_text(path).splitlines()
        except (OSError, ValueError) as exc:
            raise CandleStoreDataError(f"canonical read failed: {path}: {exc}") from exc
        for line_number, line in enumerate(lines, start=1):
            columns = line.split(",")
            if len(columns) not in (6, 10):
                raise CandleStoreDataError(f"{path}:{line_number}: expected 6 or 10 columns")
            try:
                ts = int(columns[0])
                values = [float(value) for value in columns[1:6]]
            except ValueError as exc:
                raise CandleStoreDataError(
                    f"{path}:{line_number}: non-numeric row"
                ) from exc
            if ts <= 0 or previous_ts is not None and ts <= previous_ts:
                raise CandleStoreDataError(
                    f"{path}:{line_number}: timestamp_not_strictly_increasing"
                )
            if not all(math.isfinite(value) for value in values):
                raise CandleStoreDataError(f"{path}:{line_number}: non-finite OHLCV")
            previous_ts = ts
            instant = datetime.fromtimestamp(ts, UTC)
            wall = (
                instant.replace(tzinfo=None)
                if timeframe in DAILY_TIMEFRAMES
                else instant.astimezone(zone).replace(tzinfo=None)
            )
            bar = Bar(
                time=wall,
                open=values[0],
                high=values[1],
                low=values[2],
                close=values[3],
                volume=values[4],
            )
            if resolved is not None:
                if (
                    classify_row_for_record(
                        self.data_root, resolved.record, timeframe, bar
                    )
                    is not None
                ):
                    continue
                if not label_history:
                    day = bar.time.date()
                    if day > resolved.effective_end:
                        continue
                    # Warm-up rows of the same proven life stay for preroll SMA
                    # windows; classify above already removed rows before
                    # valid_from and every other unproven row.
                    if not (preroll_active and execution) and day < resolved.effective_start:
                        continue
            bars.append(bar)

        if label_history:
            return bars  # Full validated history for a forming reference.
        if preroll_active and execution:
            if not index and timeframe in DAILY_TIMEFRAMES:
                # Match Native's period view for older KST-midnight labels
                # and multiple provider labels in the same period.
                by_period = {}
                for bar in bars:
                    day = bar.time.replace(tzinfo=UTC).astimezone(KST).date()
                    bucket, _ = period_label_bounds(day, timeframe)
                    by_period[bucket] = bar.model_copy(update={"time": datetime.combine(day, datetime.min.time())})
                bars = list(by_period.values())
            # Selection owns the physical start and C1 end. Validation above
            # still runs on every raw row and the request needs signal bars.
            return bars
        from .provider_gaps import current
        gap_input = None if index else current.get()
        if gap_input is not None:
            # File integrity/finality above always precede gap classification.
            try:
                gap_input.observe(market, symbol, timeframe, bars, start_date)
            except (OSError, ValueError, KeyError, TypeError) as exc:
                raise CandleStoreError('provider_gap_state_unavailable: backing proof unavailable') from exc
        slack = timedelta(days={"W": 10, "M": 35, "Y": 366}.get(timeframe, 4))
        range_start = start_date if resolved is None else resolved.effective_start
        range_end = end_date if resolved is None else resolved.effective_end
        if (
            not bars
            or bars[0].time.date() > range_start + slack
            or bars[-1].time.date() < range_end - slack
        ):
            missing = set()
            if bars:
                missing = {range_start + timedelta(days=n) for n in range((range_end-range_start).days+1)
                           if range_start + timedelta(days=n) < bars[0].time.date() or range_start + timedelta(days=n) > bars[-1].time.date()}
            if gap_input is None or not await gap_input.explained(self, market, symbol, timeframe, missing):
                await self._raise_range(
                    asset, market, symbol, timeframe, start_date, end_date,
                    physical_id=security_key,
                    identity_map_revision=None if resolved is None else resolved.identity_map_revision,
                )
        selected = [bar for bar in bars if label_in_requested_window(
            bar.time, range_start, range_end, timeframe=timeframe)]
        if not selected:
            await self._raise_range(
                asset, market, symbol, timeframe, start_date, end_date,
                physical_id=security_key,
                identity_map_revision=None if resolved is None else resolved.identity_map_revision,
            )
        return selected

    @staticmethod
    def _wall_zone(market: str, timeframe: str) -> ZoneInfo:
        if timeframe in DAILY_TIMEFRAMES:
            return ZoneInfo("UTC")
        return ET if market == "us" else KST

    async def _raise_range(
        self,
        asset: str,
        market: str,
        symbol: str,
        timeframe: str,
        start_date: date,
        end_date: date,
        *,
        physical_id: str | None = None,
        identity_map_revision: int | None = None,
    ) -> None:
        zone = self._wall_zone(market, timeframe)
        start = datetime.combine(start_date, time.min, zone)
        end_clock = time.min if timeframe in DAILY_TIMEFRAMES else time.max
        end = datetime.combine(end_date, end_clock, zone)
        request_id: str | None = None
        not_collected: str | None = None
        ingestion_state: str | None = None
        ingestion_error_class: str | None = None
        key = {
            "asset": asset,
            "market": market,
            "symbol": symbol,
            "timeframe": timeframe,
        }
        if physical_id is not None:
            key["physical_id"] = physical_id
            key["identity_map_revision"] = identity_map_revision
        try:
            async with httpx.AsyncClient(
                timeout=self.timeout,
                transport=self.transport,
            ) as client:
                response = await client.post(
                    f"{self.core_engine_url}/internal/candles/ingestion/store-misses",
                    json={
                        "key": key,
                        "required_start_ts": int(start.timestamp()),
                        "required_end_ts": int(end.timestamp()),
                    },
                )
            if response.status_code == 409:
                payload = response.json()
                if isinstance(payload, dict) and payload.get("status") == "not_collected":
                    not_collected = str(payload.get("reason") or "") or None
            response.raise_for_status()
            payload = response.json()
            request = payload.get("request") if isinstance(payload, dict) else None
            if isinstance(request, dict):
                request_id = str(request.get("idempotency_key") or "") or None
            ingestion = payload.get("ingestion") if isinstance(payload, dict) else None
            if isinstance(ingestion, dict):
                ingestion_state = str(ingestion.get("state") or "") or None
                ingestion_error_class = str(ingestion.get("error_class") or "") or None
        except (httpx.HTTPError, ValueError, TypeError):
            # The read still fails closed. Queue observability is best-effort only
            # when the control service itself is unavailable; no alternate data
            # source is opened here.
            request_id = None
        raise CandleStoreRangeError(
            asset=asset,
            market=market,
            symbol=symbol,
            timeframe=timeframe,
            start_date=start_date,
            end_date=end_date,
            request_id=request_id,
            not_collected=not_collected,
            ingestion_state=ingestion_state,
            ingestion_error_class=ingestion_error_class,
        )
