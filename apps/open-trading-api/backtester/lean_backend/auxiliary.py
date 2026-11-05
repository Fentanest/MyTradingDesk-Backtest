"""Canonical auxiliary projection. Independent of broker clients and LEAN runtime."""
from datetime import UTC, datetime, timedelta
from zoneinfo import ZoneInfo

from .index_year import require_coverage, visible_at

INDEX_MARKETS = dict.fromkeys(('kospi', 'kosdaq', 'kospi200'), 'krx') | dict.fromkeys(('spx', 'comp', 'dji'), 'us')


def availability(bar, target, timeframe, base_timeframe, equity_market="krx"):
    daily = timeframe in ('1d', '1w', '1mo', '1y')
    overseas = INDEX_MARKETS.get(target, equity_market) == 'us'
    zone = ZoneInfo('America/New_York' if overseas else 'Asia/Seoul')
    stamp = int(bar.time.replace(tzinfo=UTC if daily else zone).timestamp())
    if timeframe in ('1w', '1mo', '1y'):
        if not overseas:
            raise ValueError('SERIES_INPUT_UNAVAILABLE: domestic period requires proven calendar visibility')
        end = datetime.fromtimestamp(visible_at(stamp, timeframe), ZoneInfo('America/New_York'))
        return int(end.replace(tzinfo=zone).timestamp())
    if timeframe == '1d' and base_timeframe not in ('1d', '1w', '1mo', '1y'):
        if overseas:
            return int(bar.time.replace(hour=16, tzinfo=zone).timestamp())
        return stamp + 16 * 3600
    if (not daily and target in INDEX_MARKETS
            and base_timeframe not in ('1d', '1w', '1mo', '1y')):
        return stamp + int(timeframe.removesuffix('m')) * 60
    return stamp


async def visible_rows(store, rows, target, timeframe, base_timeframe, start, end, equity_market="krx"):
    if timeframe in ('1w', '1mo', '1y') and INDEX_MARKETS.get(target, equity_market) != 'us':
        labels = [int(row.time.replace(tzinfo=UTC).timestamp()) for row in rows]
        stamps = await store.domestic_period_timestamps(timeframe, labels, start, end)
        return [(row, stamps[label]) for row, label in zip(rows, labels) if label in stamps]
    return [(row, availability(row, target, timeframe, base_timeframe, equity_market)) for row in rows]


async def prepare(store, workspace, symbols, refs, base_timeframe, start, end, *, equity_market="krx", equity_reader=None):
    from kis_backtest.codegen.generator import LeanCodeGenerator
    for target, timeframe in sorted(set(refs)):
        timeframe = base_timeframe if timeframe == 'context' else timeframe
        if (target, timeframe) == ('self', base_timeframe):
            continue
        key = LeanCodeGenerator._series_key(target, timeframe)
        market = INDEX_MARKETS.get(target)
        if not market and target != 'self' and not (len(target) == 6 and target.isascii() and target.isdigit()):
            raise ValueError(f'SERIES_TARGET_UNSUPPORTED: series_target={target}')
        for symbol in symbols:
            source = symbol if target == 'self' else target
            reader = store.fetch_index if market else store.fetch_equity
            source_market = market or (equity_market if target == 'self' else 'krx')
            if not market and equity_reader is not None and timeframe.endswith('m'):
                rows = await equity_reader(source, start, end, timeframe, source_market)
            else:
                kwargs = {} if market else {'execution': True}
                rows = await reader(market=source_market, symbol=source, timeframe=timeframe,
                                    start_date=start, end_date=end, **kwargs)
            if not rows:
                raise ValueError(f'SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}')
            if market == 'us' and timeframe == '1y':
                require_coverage((int(row.time.replace(tzinfo=UTC).timestamp()) for row in rows), start, end)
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
