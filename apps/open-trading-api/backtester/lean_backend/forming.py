"""C2 projection of stored lower rows, using the Rust forming_series contract."""
import csv
from bisect import bisect_left, bisect_right
from dataclasses import dataclass
from datetime import UTC, datetime
from types import SimpleNamespace
from zoneinfo import ZoneInfo

from .auxiliary import INDEX_MARKETS, availability, missing_series_input, prepare
from .historical_store import HistoricalCandleStore

PERIOD_SECONDS = {'1d': 86400, '1w': 604800, '1mo': 2592000, '1y': 31536000}


@dataclass(frozen=True)
class MarketFormingSpec:
    """시장별 forming 입력 규약 — 시장 차이는 이 표의 값뿐이다."""
    minute_zone: ZoneInfo
    daily_bucket_zone: ZoneInfo
    lean_dir: str
    lower_labels_are_starts: bool
    filter_native_starts: bool


MARKET_FORMING_SPECS = {
    # US 봉은 구간 시작 라벨이고, 네이티브 분봉도 백테스트 시작 라벨만 쓴다.
    'us': MarketFormingSpec(ZoneInfo('America/New_York'), ZoneInfo('America/New_York'),
                            'usa', True, True),
    # 국장 봉은 구간 종료 라벨이고 LEAN 디렉터리는 krx 다.
    'krx': MarketFormingSpec(ZoneInfo('Asia/Seoul'), UTC, 'krx', False, False),
}
MARKET_FORMING_SPECS['kr'] = MARKET_FORMING_SPECS['krx']


def market_forming_spec(market):
    """표에 없는 시장은 기존처럼 국장 규약으로 다룬다."""
    return MARKET_FORMING_SPECS.get(market, MARKET_FORMING_SPECS['krx'])


def forming_rows(base, lower, timeframe, base_timeframe, market, native_labels=()):
    """Return (base timestamp, OHLCV); never consume a later lower timestamp."""
    spec = market_forming_spec(market)
    width = lambda tf: PERIOD_SECONDS.get(tf, int(tf[:-1]) * 60 if tf.endswith('m') else 0)
    if width(timeframe) <= width(base_timeframe):
        return []
    seconds = width(timeframe) if timeframe.endswith('m') else None
    anchor = None
    def bucket(stamp):
        if seconds:
            source = stamp - width(base_timeframe) if spec.lower_labels_are_starts else stamp
            origin = 0 if anchor is None else anchor
            adjust = 0 if spec.lower_labels_are_starts else 1
            return origin + (source - origin - adjust) // seconds * seconds
        at = datetime.fromtimestamp(
            stamp,
            spec.minute_zone if base_timeframe.endswith('m') else spec.daily_bucket_zone,
        )
        if timeframe == '1d': return at.year, at.month, at.day
        if timeframe == '1w': return at.isocalendar()[:2]
        if timeframe == '1mo': return at.year, at.month
        return (at.year,)
    result, cursor, key, priced, last, volume = [], 0, None, None, None, 0
    lower_stamps = [row[0] for row in lower] if seconds else []
    for stamp in base:
        if seconds:
            count = bisect_right(native_labels, stamp - seconds if spec.lower_labels_are_starts else stamp)
            anchor = native_labels[count - 1] if count else None
            expected = bucket(stamp)
            if key != expected:
                key, priced, last, volume = None, None, None, 0
                cursor = (bisect_left(lower_stamps, expected + width(base_timeframe)) if spec.lower_labels_are_starts
                          else bisect_right(lower_stamps, expected))
        while cursor < len(lower) and lower[cursor][0] <= stamp:
            at, values = lower[cursor]
            cursor += 1
            if key != bucket(at):
                key, priced, volume = bucket(at), None, 0
            o, h, low, c, v = values
            last, volume = c, volume + v
            if v > 0:
                priced = (o, h, low, c) if priced is None else (priced[0], max(priced[1], h), min(priced[2], low), c)
        if key == bucket(stamp):
            result.append((stamp, (*priced, volume) if priced else (last, last, last, last, 0)))
    return result


async def prepare_forming(store, workspace, symbols, references, base_timeframe, start, end,
                          market, equity_reader):
    """Use the already projected primary clock and the same lower-row readers."""
    from kis_backtest.codegen.generator import LeanCodeGenerator
    spec = market_forming_spec(market)
    daily = base_timeframe in PERIOD_SECONDS
    clock = UTC if daily else spec.minute_zone
    for (target, timeframe), kinds in references.items():
        if 'forming' not in kinds:
            continue
        timeframe = base_timeframe if timeframe == 'context' else timeframe
        if (target, timeframe) == ('self', base_timeframe):
            continue  # Rust uses the current primary bar, not an auxiliary aggregate.
        key = LeanCodeGenerator._series_key(target, timeframe)
        for symbol in symbols:
            # Optional history is local to this symbol, just as Rust's context.
            if kinds == {'forming'} and (target, timeframe) != ('self', base_timeframe):
                try:
                    await prepare(store, workspace, [symbol], [(target, timeframe)], base_timeframe,
                                  start, end, equity_market=market, equity_reader=equity_reader)
                except (RuntimeError, ValueError) as error:
                    if not missing_series_input(error):
                        raise
                    path = workspace.data_dir / 'auxiliary' / key / f'{symbol.lower()}.csv'
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text('')
                    from .preroll import current
                    if current.get() is not None:
                        current.get().record_available(symbol if target == 'self' else target, target, timeframe, 0)
            primary = workspace.data_dir / 'equity' / spec.lean_dir / ('daily' if daily else 'minute') / f'{symbol.lower()}.csv'
            base, base_rows, labels = [], [], {}
            for cols in csv.reader(primary.open()):
                fmt = '%Y%m%d' if len(cols[0]) == 8 else '%Y%m%d %H:%M:%S' if len(cols[0]) == 17 else '%Y%m%d %H:%M'
                label = datetime.strptime(cols[0], fmt)
                # Rust shifts date-labelled bases/operands to C1 before C2
                # bucketing. Keep the LEAN CSV label separate from that clock.
                stamp = (availability(SimpleNamespace(time=label), 'self', base_timeframe, '1m', market)
                         if daily and len(cols[0]) == 8 else int(label.replace(tzinfo=clock).timestamp()))
                labels[stamp] = label
                base.append(stamp)
                base_rows.append((stamp, tuple(map(float, cols[1:]))))
            lower = base_rows if target == 'self' else []
            if target != 'self':
                source_market = INDEX_MARKETS.get(target, market)
                try:
                    if target in INDEX_MARKETS:
                        rows = await store.fetch_index(market=source_market, symbol=target, timeframe=base_timeframe, start_date=start, end_date=end)
                    elif not daily:
                        rows = await equity_reader(target, start, end, base_timeframe, source_market)
                    else:
                        rows = await store.fetch_equity(market=source_market, symbol=target, timeframe=base_timeframe, start_date=start, end_date=end, execution=True)
                    lower = [(availability(b, target, base_timeframe, '1m' if daily else base_timeframe, market),
                              tuple(getattr(b, f) for f in ('open', 'high', 'low', 'close', 'volume'))) for b in rows]
                except (RuntimeError, ValueError) as error:
                    if not missing_series_input(error):
                        raise
                    lower = []
            native_labels = []
            source = symbol if target == 'self' else target
            has_period = getattr(store, 'has_equity_period', None)
            if timeframe.endswith('m') and target not in INDEX_MARKETS and has_period is not None:
                # The real store resolves the requested life; test doubles keep
                # their positional-only probes.
                dated = isinstance(store, HistoricalCandleStore)
                present = (has_period(market, source, timeframe, start_date=start, end_date=end)
                           if dated else has_period(market, source, timeframe))
                if present:
                    try:
                        native_labels = (await store.native_minute_labels(
                            market, source, timeframe, start_date=start, end_date=end,
                        ) if dated else await store.native_minute_labels(market, source, timeframe))
                        if spec.filter_native_starts:
                            from .equity_data import execution_order_window, us_minute_admitted
                            daytime = execution_order_window.get() == 'daytime'
                            native_labels = [at for at in native_labels if us_minute_admitted(at, int(timeframe[:-1]), daytime)]
                    except (RuntimeError, ValueError) as error:
                        if not missing_series_input(error):
                            raise
                        pass  # Only an absent upper input is optional.
            projected = forming_rows(base, lower, timeframe, base_timeframe, market, native_labels)
            path = workspace.data_dir / 'auxiliary' / key / f'{symbol.lower()}.forming.csv'
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(''.join(labels[at].strftime('%Y%m%d %H:%M:%S') + ',' + ','.join(map(str, values)) + '\n' for at, values in projected))
