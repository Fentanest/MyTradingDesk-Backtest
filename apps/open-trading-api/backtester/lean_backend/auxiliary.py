"""Canonical auxiliary projection. Independent of broker clients and LEAN runtime."""
import asyncio
from datetime import UTC, datetime, time
from zoneinfo import ZoneInfo

from .historical_store import (
    CandleStoreRangeError,
    label_in_requested_window,
    period_label_bounds,
)


class SeriesInputUnavailable(ValueError):
    """No rows for a requested series; never represents a read/parse error."""


def missing_series_input(error):
    # Service adapters preserve the typed cause when adding user guidance.
    while error is not None:
        if isinstance(error, (CandleStoreRangeError, SeriesInputUnavailable)):
            return True
        error = error.__cause__
    return False


INDEX_MARKETS = dict.fromkeys(('kospi', 'kosdaq', 'kospi200'), 'krx') | dict.fromkeys(('spx', 'comp', 'dji'), 'us')


def availability(bar, target, timeframe, base_timeframe, equity_market="krx"):
    daily = timeframe in ('1d', '1w', '1mo', '1y')
    overseas = INDEX_MARKETS.get(target, equity_market) == 'us'
    zone = ZoneInfo('America/New_York' if overseas else 'Asia/Seoul')
    stamp = int(bar.time.replace(tzinfo=UTC if daily else zone).timestamp())
    if daily:
        # All closed operands use the same C1 clock, including daily-frame subscriptions.
        _, last = period_label_bounds(bar.time.date(), timeframe)
        return int(datetime.combine(last, time(16), zone if overseas else UTC).timestamp())
    if (not daily and target in INDEX_MARKETS
            and base_timeframe not in ('1d', '1w', '1mo', '1y')):
        return stamp + int(timeframe.removesuffix('m')) * 60
    return stamp


async def visible_rows(store, rows, target, timeframe, base_timeframe, start, end, equity_market="krx"):
    # The raw reader preserves a provider label covering the request; a
    # closed operand must also settle by the requested end on the base clock.
    from .equity_data import execution_as_of
    from .preroll import market_clock
    clock = market_clock(equity_market, base_timeframe)
    end_at = min(datetime.combine(end, time(23, 59, 59), clock), execution_as_of.get() or datetime.now(UTC))
    return [(row, instant) for row in rows
            if label_in_requested_window(row.time, start, end, timeframe=timeframe)
            and (instant := availability(row, target, timeframe, base_timeframe, equity_market)) <= end_at.timestamp()]


async def prepare(store, workspace, symbols, refs, base_timeframe, start, end, *,
                  equity_market="krx", equity_reader=None, equity_source_reader=None):
    from kis_backtest.codegen.generator import (
        LeanCodeGenerator,
        is_equity_series_target,
    )

    from .preroll import current, market_clock
    prep = current.get()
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
            if not market and timeframe in {"1d", "1w", "1mo", "1y", "D", "W", "M", "Y"}:
                from .basis_changes import current as basis_changes
                basis_input = basis_changes.get()
                if basis_input is not None:
                    basis_input.observe(equity_market, source, timeframe)
            reader = store.fetch_index if market else store.fetch_equity
            source_market = market or equity_market
            minute_source = None
            if not market and equity_source_reader is not None and timeframe.endswith('m'):
                minute_source, rows, period = await equity_source_reader(source, start, end, timeframe, source_market)
            elif not market and equity_reader is not None and timeframe.endswith('m'):
                rows = await equity_reader(source, start, end, timeframe, source_market)
            else:
                kwargs = ({"execution": True} if prep is not None or not market else {})
                rows = await reader(market=source_market, symbol=source, timeframe=timeframe,
                                    start_date=start, end_date=end, **kwargs)
            if not rows:
                raise SeriesInputUnavailable(f'SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}')
            lines = []
            if prep is None:
                projected = await visible_rows(store, rows, target, timeframe, base_timeframe, start, end, equity_market)
            else:
                projected = await asyncio.to_thread(
                    prep.select, rows, source_market, source, timeframe, target,
                    minute_end_label=market is None and timeframe.endswith("m"),
                )
            if prep is not None and not market:
                from .historical_store import normalize_timeframe
                from .provider_gaps import current as provider_gaps
                gaps = provider_gaps.get()
                if gaps is not None and minute_source is not None:
                    gaps.observe_prepared(
                        source_market, source, period, minute_source, projected,
                        minutes=int(timeframe.removesuffix("m")),
                    )
                elif gaps is not None and timeframe in {"1d", "1w", "1mo", "1y"}:
                    gaps.observe_prepared(
                        source_market, source, normalize_timeframe(timeframe), rows, projected,
                    )
            if not projected:
                if prep is None:
                    raise SeriesInputUnavailable(f'SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: no closed bars')
            for bar, stamp in projected:
                # The existing primary CSV clock is market-local for minutes,
                # and UTC date notation for daily frames.
                clock = market_clock(equity_market, base_timeframe)
                when = datetime.fromtimestamp(stamp, clock).strftime('%Y%m%d %H:%M:%S')
                lines.append(when + ',' + ','.join(str(getattr(bar, f)) for f in ('open', 'high', 'low', 'close', 'volume')))
            path = workspace.data_dir / 'auxiliary' / key / f'{symbol.lower()}.csv'
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('\n'.join(lines) + ('\n' if lines else ''))
