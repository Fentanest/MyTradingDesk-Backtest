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

import hashlib
import json
import logging
import math
from calendar import monthrange
from dataclasses import dataclass
from datetime import UTC, date, datetime, time, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import httpx
from kis_backtest.models.market_data import Bar, IndexBar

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


class CandleStoreFinalityError(CandleStoreError):
    """An observation is pending, or requires reimport evidence; never a store miss."""

    def __init__(self, symbol: str, day: date, verdict: bool | None, *, proof_error: bool = False) -> None:
        self.code = ("KRX_PROOF_UNAVAILABLE" if proof_error else
                     "KRX_FINALITY_PENDING" if verdict is False else "KRX_REIMPORT_REQUIRED")
        super().__init__(f"{self.code}: {symbol}: {day}")


@dataclass(frozen=True)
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
        self.root = data_root / "candle-store"
        # Exact RO overlay from CORE_ENGINE_DATA_DIR in docker-compose.yml.
        self.row_proofs = data_root / "candle-ingestion/row-proofs"
        self.core_engine_url = core_engine_url.rstrip("/")
        self.timeout = timeout
        self.transport = transport

    def latest_confirmed_end_date(self, symbols: list[str], interval: str, market: str = "kr", venue: str = "krx") -> str | None:
        """Read the selected physical axis only; never enqueue or infer finality by age."""
        if market not in {"kr", "us"} or venue not in ({"us", "krx"} if market == "us" else {"krx", "nxt", "unified"}):
            raise ValueError("시장·거래소를 확인하세요")
        physical = "us" if market == "us" else venue
        timeframe = normalize_timeframe(interval)
        if timeframe not in DAILY_TIMEFRAMES or not symbols:
            return None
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
            path = self.root / physical / timeframe / f"{symbol}.csv"
            if not path.is_file() or path.with_suffix(".csv.recovery-conflict").exists():
                return None
            proofs: dict[str, dict] = {}
            found = None
            for line in reversed(path.read_text(encoding="utf-8").splitlines()):
                columns = line.split(",")
                if len(columns) not in (6, 10):
                    raise CandleStoreDataError("확정 봉 자료를 확인할 수 없습니다")
                if self._end_date_row_final(columns, path, proofs, physical):
                    found = datetime.fromtimestamp(int(columns[0]), UTC).date().isoformat()
                    break
            if found is None:
                return None
            if timeframe != "D":
                # W/M/Y labels may be a period's first day. The date input needs
                # an actual final trading day, not that bucket label or a guessed weekday.
                bucket = date.fromisoformat(found)
                first = (bucket - timedelta(days=bucket.weekday()) if timeframe == "W" else
                         date(bucket.year, bucket.month, 1) if timeframe == "M" else date(bucket.year, 1, 1))
                last = (first + timedelta(days=6) if timeframe == "W" else
                        date(bucket.year, bucket.month, monthrange(bucket.year, bucket.month)[1]) if timeframe == "M" else date(bucket.year, 12, 31))
                daily_path = self.root / physical / "D" / f"{symbol}.csv"
                if not daily_path.is_file() or daily_path.with_suffix(".csv.recovery-conflict").exists():
                    return None
                found = None
                for line in reversed(daily_path.read_text(encoding="utf-8").splitlines()):
                    columns = line.split(",")
                    if len(columns) not in (6, 10):
                        raise CandleStoreDataError("확정 봉 자료를 확인할 수 없습니다")
                    day = datetime.fromtimestamp(int(columns[0]), UTC).date()
                    if first <= day <= last and self._end_date_row_final(columns, daily_path, proofs, physical):
                        found = day.isoformat()
                        break
                if found is None:
                    return None
            latest.append(found)
        return min(latest)

    def _end_date_row_final(self, columns, path, proofs, market):
        if market == "krx":
            return self._krx_final(columns, path, proofs) is True
        try:
            self._require_execution_proof(columns, path, proofs, path.parent.name, market=market)
            return True
        except CandleStoreError:
            # No bound, closed provider evidence: keep the manual-date workflow.
            return False

    async def domestic_period_timestamps(self, timeframe, labels, start, end):
        """Use replay's proven calendar clock; an unavailable authority fails closed."""
        try:
            async with httpx.AsyncClient(timeout=self.timeout, transport=self.transport) as client:
                response = await client.post(
                    f'{self.core_engine_url}/internal/candles/auxiliary-visibility',
                    json=dict(timeframe=timeframe, labels=labels,
                              start_date=start.isoformat(), end_date=end.isoformat()))
            response.raise_for_status()
            stamps = {int(k): int(v) for k, v in response.json()['timestamps'].items()}
            if any(k not in labels or v < k for k, v in stamps.items()):
                raise ValueError('invalid source visibility response')
            return stamps
        except (httpx.HTTPError, ValueError, KeyError, TypeError, AttributeError) as exc:
            raise CandleStoreError('SERIES_INPUT_UNAVAILABLE: domestic period calendar visibility') from exc

    def has_equity_period(self, market, symbol, period):
        path = self.root / _safe_component(market) / _safe_component(period) / f"{_safe_component(symbol.upper())}.csv"
        return path.is_file() and path.stat().st_size > 0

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

    def _require_execution_proof(self, columns, path, proofs, timeframe, *, market="us"):
        """Retained source evidence, not age or file existence, proves closure.

        Daily date suggestions conservatively require a response after the whole
        local day/period ended. This does not certify history coverage or execution.
        """
        try:
            if len(columns) != 10 or columns[6] not in ({'ls'} if market == 'us' else {'ls', 'kis'}) or columns[7] in {'', 'unknown'}:
                raise ValueError('attributed provider rows required')
            content = hashlib.sha256(','.join(columns[:8]).encode()).hexdigest()
            proof_id = columns[8]
            if len(proof_id) != 64 or any(c not in '0123456789abcdef' for c in proof_id):
                raise ValueError('invalid proof id')
            if hashlib.sha256((content + proof_id).encode()).hexdigest() != columns[9]:
                raise ValueError('row hash mismatch')
            if proof_id not in proofs:
                payload = (self.row_proofs / f'{proof_id}.json').read_bytes()
                if hashlib.sha256(payload).hexdigest() != proof_id:
                    raise ValueError('proof hash mismatch')
                proofs[proof_id] = json.loads(payload)
            proof = proofs[proof_id]
            if (proof['coordinate'] != path.relative_to(self.root.parent).as_posix()
                    or proof['source'] != columns[6] or proof['price_basis'] != columns[7]
                    or content not in proof['row_content_hashes']):
                raise ValueError('proof coordinate/source/basis/row mismatch')
            stamp = int(columns[0])
            if timeframe in DAILY_TIMEFRAMES:
                label = datetime.fromtimestamp(stamp, UTC)
                end = (label + timedelta(days=1) if timeframe == 'D' else
                       label + timedelta(days=7-label.weekday()) if timeframe == 'W' else
                       datetime(label.year + (label.month == 12), label.month % 12 + 1, 1, tzinfo=UTC) if timeframe == 'M' else
                       datetime(label.year + 1, 1, 1, tzinfo=UTC))
                closed = end.replace(tzinfo=ET if market == 'us' else KST).timestamp()
            else:
                closed = stamp + int(timeframe.removesuffix('m')) * 60
            expected_tr = ('g3204' if timeframe in DAILY_TIMEFRAMES else 'g3203') if market == 'us' else ('t8451' if columns[6] == 'ls' else 'FHKST03010100')
            # A provider page can cover thousands of rows. Verify its retained
            # bytes once per read, while checking each row's own closure below.
            if '_execution_confirmed_at' not in proof:
                confirmed_at = 0
                for page in proof['provider_proofs']:
                    response_hash = page['response_hash']
                    if len(response_hash) != 64 or any(c not in '0123456789abcdef' for c in response_hash):
                        raise ValueError('invalid response hash')
                    reference = f"candle-ingestion/provider-raw/{response_hash}.json"
                    if (page['raw_response_ref'] != reference
                            or hashlib.sha256((self.root.parent / reference).read_bytes()).hexdigest() != response_hash):
                        raise ValueError('raw response hash mismatch')
                    at = datetime.fromisoformat(page['response_at'])
                    if (page['provider'] == columns[6] and page['endpoint_tr'] == expected_tr
                            and page['http_status'] == 200 and page.get('rows_quarantined', 0) == 0
                            and not page.get('partial_resume_cursor') and page.get('end_proof') is not None
                            and at.tzinfo is not None and at.timestamp() <= datetime.now(UTC).timestamp()):
                        confirmed_at = max(confirmed_at, at.timestamp())
                proof['_execution_confirmed_at'] = confirmed_at
            if proof['_execution_confirmed_at'] < closed:
                raise ValueError('confirmed provider coverage missing')
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
            raise CandleStoreError(f'historical_data_unavailable: {market.upper()} source proof unavailable: {path.name}: {exc}') from exc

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
    ) -> list[IndexBar]:
        market = market.strip().lower()
        physical = normalize_timeframe(timeframe)
        mapped = map_index_symbol(market, symbol)
        if market == 'us' and physical == 'Y':
            from .index_year import read_years, require_coverage
            if symbol not in ('spx', 'comp', 'dji'):
                raise CandleStoreError(f'SERIES_TARGET_UNSUPPORTED: {symbol}')
            try:
                rows = read_years(self.root / 'index' / 'us' / 'M' / f'{mapped}.csv',
                                  int(datetime.now(UTC).timestamp()))
                require_coverage((row['ts'] for row in rows), start_date, end_date)
            except ValueError as exc:
                raise CandleStoreError(str(exc)) from exc
            return [IndexBar(time=datetime.fromtimestamp(r['ts'], UTC).replace(tzinfo=None),
                             **dict(zip(('open', 'high', 'low', 'close', 'volume'), r['ohlcv'])))
                    for r in rows if start_date.year <= datetime.fromtimestamp(r['ts'], UTC).year <= end_date.year]
        bars = await self._fetch(
            asset="index_kr" if market == "krx" else "index_us",
            market=market,
            symbol=mapped,
            timeframe=physical,
            start_date=start_date,
            end_date=end_date,
            index=True,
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
    ) -> list[Bar]:
        if start_date > end_date:
            raise CandleStoreDataError("candle-store start_date is after end_date")
        market = _safe_component(market)
        timeframe = _safe_component(timeframe)
        symbol = _safe_component(symbol)
        if not index and is_trashed(self.root.parent, "us" if market == "us" else "kr", symbol):
            raise CandleStoreRangeError(asset, market, symbol, timeframe, start_date, end_date, not_collected="휴지통")
        path = self.root
        if index:
            path = path / "index"
        path = path / market / timeframe / f"{symbol}.csv"
        if not path.is_file() or path.stat().st_size == 0:
            await self._raise_range(
                asset, market, symbol, timeframe, start_date, end_date
            )

        zone = self._wall_zone(market, timeframe)
        bars: list[Bar] = []
        previous_ts: int | None = None
        proofs: dict[str, dict] = {}
        if path.with_suffix(".csv.recovery-conflict").exists():
            raise CandleStoreDataError(f"{path}: recovery_conflict")
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except OSError:
            await self._raise_range(
                asset, market, symbol, timeframe, start_date, end_date
            )
            raise AssertionError("unreachable")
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
            if (not index and market == "krx" and timeframe in DAILY_TIMEFRAMES
                    and start_date <= wall.date() <= end_date):
                # Never silently shorten a requested strategy range to the last
                # final row, or let the ordinary four-day coverage slack hide it.
                verdict = self._krx_final(columns, path, proofs)
                if verdict is not True:
                    raise CandleStoreFinalityError(symbol, wall.date(), verdict)
            if (execution and not index and market == "us" and timeframe != "D"
                    and start_date <= wall.date() <= end_date):
                self._require_execution_proof(columns, path, proofs, timeframe)
            bars.append(
                Bar(
                    time=wall,
                    open=values[0],
                    high=values[1],
                    low=values[2],
                    close=values[3],
                    volume=values[4],
                )
            )

        from .provider_gaps import current
        gap_input = None if index else current.get()
        if gap_input is not None:
            # File integrity/finality above always precede gap classification.
            try:
                gap_input.observe(market, symbol, timeframe, bars, start_date)
            except (OSError, ValueError, KeyError, TypeError) as exc:
                raise CandleStoreError('provider_gap_state_unavailable: backing proof unavailable') from exc
        slack = timedelta(days={"W": 10, "M": 35, "Y": 366}.get(timeframe, 4))
        if (
            not bars
            or bars[0].time.date() > start_date + slack
            or bars[-1].time.date() < end_date - slack
        ):
            missing = set()
            if bars:
                missing = {start_date + timedelta(days=n) for n in range((end_date-start_date).days+1)
                           if start_date + timedelta(days=n) < bars[0].time.date() or start_date + timedelta(days=n) > bars[-1].time.date()}
            if gap_input is None or not await gap_input.explained(self, market, symbol, timeframe, missing):
                await self._raise_range(asset, market, symbol, timeframe, start_date, end_date)
        selected = [bar for bar in bars if start_date <= bar.time.date() <= end_date]
        if not selected:
            await self._raise_range(
                asset, market, symbol, timeframe, start_date, end_date
            )
        return selected

    def _krx_final(self, columns: list[str], path: Path, proofs: dict[str, dict]) -> bool | None:
        # F2 user decision: pre-aftermarket buckets retain historical finality,
        # even with old KIS proofs or no calendar coverage. Crossing buckets do not.
        day = datetime.fromtimestamp(int(columns[0]), UTC).date()
        period = path.parent.name
        bucket_end = (day + timedelta(days=6-day.weekday()) if period == "W" else
                      date(day.year, day.month, monthrange(day.year, day.month)[1]) if period == "M" else
                      date(day.year, 12, 31) if period == "Y" else day)
        if bucket_end < date(2026, 9, 14):
            return True
        try:
            if len(columns) != 10 or columns[6] != "kis":
                return None
            proof_id = columns[8]
            if len(proof_id) != 64 or any(c not in "0123456789abcdef" for c in proof_id):
                return None
            if proof_id not in proofs:
                payload = (self.row_proofs / f"{proof_id}.json").read_bytes()
                if hashlib.sha256(payload).hexdigest() != proof_id:
                    raise ValueError("proof_hash_mismatch")
                proofs[proof_id] = json.loads(payload)
            proof = proofs[proof_id]
            content = hashlib.sha256(",".join(columns[:8]).encode()).hexdigest()
            if (proof.get("coordinate") != path.relative_to(self.root.parent).as_posix()
                    or proof.get("source") != "kis" or proof.get("price_basis") != columns[7]
                    or content not in proof.get("row_content_hashes", [])
                    or hashlib.sha256((content + proof_id).encode()).hexdigest() != columns[9]):
                raise ValueError("proof_row_binding_mismatch")
            verdicts = proof.get("krx_finality")
            if verdicts is None:
                return None
            verdict = verdicts.get(content)
            return verdict if type(verdict) is bool else None
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
            logger.warning("KRX proof unavailable: symbol=%s date=%s proof=%s cause=%s: %s",
                           path.stem, day, columns[8], type(exc).__name__, exc)
            raise CandleStoreFinalityError(path.stem, day, None, proof_error=True) from exc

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
    ) -> None:
        zone = self._wall_zone(market, timeframe)
        start = datetime.combine(start_date, time.min, zone)
        end_clock = time.min if timeframe in DAILY_TIMEFRAMES else time.max
        end = datetime.combine(end_date, end_clock, zone)
        request_id: str | None = None
        not_collected: str | None = None
        ingestion_state: str | None = None
        ingestion_error_class: str | None = None
        try:
            async with httpx.AsyncClient(
                timeout=self.timeout,
                transport=self.transport,
            ) as client:
                response = await client.post(
                    f"{self.core_engine_url}/internal/candles/ingestion/store-misses",
                    json={
                        "key": {
                            "asset": asset,
                            "market": market,
                            "symbol": symbol,
                            "timeframe": timeframe,
                        },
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
