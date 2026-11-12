"""Canonical auxiliary projection. Independent of broker clients and LEAN runtime."""
from datetime import UTC, date, datetime, time, timedelta
from zoneinfo import ZoneInfo

from .historical_store import label_in_requested_window


INDEX_MARKETS = dict.fromkeys(('kospi', 'kosdaq', 'kospi200'), 'krx') | dict.fromkeys(('spx', 'comp', 'dji'), 'us')


def availability(bar, target, timeframe, base_timeframe, equity_market="krx"):
    daily = timeframe in ('1d', '1w', '1mo', '1y')
    overseas = INDEX_MARKETS.get(target, equity_market) == 'us'
    zone = ZoneInfo('America/New_York' if overseas else 'Asia/Seoul')
    stamp = int(bar.time.replace(tzinfo=UTC if daily else zone).timestamp())
    if timeframe in ('1w', '1mo', '1y'):
        # C1: a period is visible at its last date's daily clock (no calendar).
        day = bar.time.date()
        last = (day + timedelta(days=6 - day.weekday()) if timeframe == '1w' else
                (date(day.year + (day.month == 12), day.month % 12 + 1, 1) - timedelta(days=1)) if timeframe == '1mo' else
                date(day.year, 12, 31))
        if base_timeframe in ('1d', '1w', '1mo', '1y'):
            return int(datetime.combine(last, time.min, UTC).timestamp())
        return int(datetime.combine(last, time(16), zone if overseas else UTC).timestamp())
    if timeframe == '1d' and base_timeframe not in ('1d', '1w', '1mo', '1y'):
        if overseas:
            return int(bar.time.replace(hour=16, tzinfo=zone).timestamp())
        return stamp + 16 * 3600
    if (not daily and target in INDEX_MARKETS
            and base_timeframe not in ('1d', '1w', '1mo', '1y')):
        return stamp + int(timeframe.removesuffix('m')) * 60
    return stamp


async def visible_rows(store, rows, target, timeframe, base_timeframe, start, end, equity_market="krx"):
    # Share the reader's label semantics, including synthesized index years.
    # Calendar/proof/finality and C1 availability are separate concerns.
    return [(row, availability(row, target, timeframe, base_timeframe, equity_market))
            for row in rows if label_in_requested_window(
                row.time, start, end, timeframe=timeframe, us_index=INDEX_MARKETS.get(target) == "us")]


async def prepare(store, workspace, symbols, refs, base_timeframe, start, end, *, equity_market="krx", equity_reader=None):
    from kis_backtest.codegen.generator import LeanCodeGenerator, is_equity_series_target
    for target, timeframe in sorted(set(refs)):
        timeframe = base_timeframe if timeframe == 'context' else timeframe
        if (target, timeframe) == ('self', base_timeframe):
            continue
        key = LeanCodeGenerator._series_key(target, timeframe)
        market = INDEX_MARKETS.get(target)
        if not market and target != 'self' and not is_equity_series_target(target, equity_market):
            raise ValueError(f'SERIES_TARGET_UNSUPPORTED: series_target={target}')
        for symbol in symbols:
            source = symbol if target == 'self' else target
            reader = store.fetch_index if market else store.fetch_equity
            source_market = market or equity_market
            if not market and equity_reader is not None and timeframe.endswith('m'):
                rows = await equity_reader(source, start, end, timeframe, source_market)
            else:
                kwargs = {} if market else {'execution': True}
                rows = await reader(market=source_market, symbol=source, timeframe=timeframe,
                                    start_date=start, end_date=end, **kwargs)
            if not rows:
                raise ValueError(f'SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}')
            lines = []
            projected = await visible_rows(store, rows, target, timeframe, base_timeframe, start, end, equity_market)
            if not projected:
                raise ValueError(f'SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: no closed bars')
            for bar, stamp in projected:
                # The existing primary CSV clock is market-local for minutes,
                # and UTC date notation for daily frames.
                clock = UTC if base_timeframe in ('1d', '1w', '1mo', '1y') else ZoneInfo('America/New_York' if equity_market == 'us' else 'Asia/Seoul')
                when = datetime.fromtimestamp(stamp, clock).strftime('%Y%m%d %H:%M:%S')
                lines.append(when + ',' + ','.join(str(getattr(bar, f)) for f in ('open', 'high', 'low', 'close', 'volume')))
            path = workspace.data_dir / 'auxiliary' / key / f'{symbol.lower()}.csv'
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('\n'.join(lines) + '\n')
