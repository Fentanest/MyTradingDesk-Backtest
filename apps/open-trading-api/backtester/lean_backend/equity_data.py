"""Primary LEAN projection: one algorithm, market clocks/labels as inputs."""
import json
from collections import defaultdict
from contextvars import ContextVar
from datetime import UTC, datetime, timedelta
from functools import lru_cache
from pathlib import Path
from zoneinfo import ZoneInfo

from kis_backtest.models.market_data import Bar

INPUTS = {
    'krx': dict(zone='Asia/Seoul', store='krx', market='kr', venue='krx',
                session=None, session_contract=None, end_label=True, allow_1m_fallback=True, name='국내 주식'),
    'us': dict(zone='America/New_York', store='usa', market='us', venue='regular',
               session='regular', session_contract='generated_us_session_contract.json', end_label=False, allow_1m_fallback=False, name='주식'),
}


execution_as_of = ContextVar('equity_execution_as_of', default=None)
# D528: the requested US order window decides whether the 20:00-04:00 ET daytime
# session is part of the chronological minute input. Set per backtest run.
execution_order_window = ContextVar('equity_execution_order_window', default=None)


@lru_cache(maxsize=1)
def _us_daytime_window():
    contract = json.loads(Path(__file__).with_name(INPUTS['us']['session_contract']).read_text())
    return contract['projections']['evaluation_sessions']['daytime']


def us_backtest_minute_start(wall):
    """Admit provider start labels outside the overnight daytime session."""
    daytime = _us_daytime_window()
    minute = wall.hour * 60 + wall.minute
    return daytime['close_min'] <= minute < daytime['open_min']


@lru_cache(maxsize=1)
def _us_session_windows():
    contract = json.loads(Path(__file__).with_name(INPUTS['us']['session_contract']).read_text())
    return contract['windows'], _us_daytime_window()['open_min']


def us_session_at(wall):
    """(code, trading_date) of an ET wall time, like Rust ``us_session::at``.

    The 20:00+ daytime session belongs to the next trading date, and a Saturday
    or Sunday trading date is ``closed`` (Fri 20:00 .. Sun 19:59 ET)."""
    windows, rollover = _us_session_windows()
    minute = wall.hour * 60 + wall.minute
    code = next((w['code'] for w in windows if w['start_min'] <= minute < w['end_min']), 'closed')
    trading_date = wall.date() + timedelta(days=1 if minute >= rollover else 0)
    return ('closed' if trading_date.weekday() >= 5 else code), trading_date


def us_minute_admitted(start_epoch, minutes, daytime):
    """Whether a native US minute bar belongs to the chronological input line.

    ``chronological_with_daytime`` (order window ``daytime``) keeps every open
    session; ``chronological_pre_reg_after`` keeps premarket/regular/after only.
    Either way the whole bar must lie in one open session day: a bar crossing
    the 20:00 ET trading-date edge is excluded (shared D528 contract)."""
    zone = ZoneInfo(INPUTS['us']['zone'])
    first = us_session_at(datetime.fromtimestamp(start_epoch, zone))
    last = us_session_at(datetime.fromtimestamp(start_epoch + minutes * 60 - 1, zone))
    allowed = {'premarket', 'regular', 'after', 'daytime'} if daytime else {'premarket', 'regular', 'after'}
    return first[0] in allowed and last[0] in allowed and first[1] == last[1]


def minute_labels(day, calendar, market):
    """Consume retained official windows; never infer weekdays or session times."""
    profile = INPUTS[market]
    official = calendar.get('official_schedule')
    if (not calendar.get('proof') or official is None or not official.get('date_admissible')
            or calendar.get('state') not in {'confirmed_open', 'rule_projected_open'}):
        raise ValueError('historical_data_unavailable: minute calendar unavailable')
    windows = calendar['proof'].get('official', {}).get('entry', {}).get('resolved_windows')
    if not windows:
        raise ValueError('historical_data_unavailable: minute boundaries unavailable')
    midnight = datetime.combine(day, datetime.min.time(), ZoneInfo(profile['zone']))
    labels = set()
    for window in windows:
        emission = window['emission']
        if emission == 'None' or profile['session'] and window['code'] != profile['session']:
            continue
        if emission not in {'Continuous', 'SinglePrintAtBoundary'}:
            raise ValueError('historical_data_unavailable: unknown minute emission')
        start, end = (int((midnight + timedelta(seconds=window[k])).timestamp()) for k in ('start', 'end'))
        if start >= end:
            raise ValueError('historical_data_unavailable: invalid minute window')
        if emission == 'SinglePrintAtBoundary':
            labels.add(start)
        else:
            # KIS is end labelled, LS is start labelled. Final partial minutes
            # have their actual window end, not a guessed nominal close.
            for stamp in range(start, end, 60):
                labels.add(min(stamp + 60, end) if profile['end_label'] else stamp)
    if not labels:
        raise ValueError('historical_data_unavailable: selected session unavailable')
    return labels


def project_minutes(bars, minutes, market, *, native=False, as_of=None, order_window=None):
    """Aggregate received rows in the existing market grid; never fill gaps."""
    profile = INPUTS[market]
    order_window = order_window or execution_order_window.get()
    zone = ZoneInfo(profile['zone'])
    as_of = as_of or execution_as_of.get() or datetime.now(UTC)
    width = minutes * 60

    def epoch(bar):
        return int(bar.time.replace(tzinfo=zone).timestamp())

    if not profile['allow_1m_fallback'] and not native:
        raise ValueError(f'historical_data_unavailable: native minute backing required: {minutes}m')

    grouped = defaultdict(list)
    previous = None
    for bar in bars:
        stamp = epoch(bar)
        if previous is not None and stamp <= previous:
            raise ValueError('historical_data_unavailable: minute labels not increasing')
        previous = stamp
        if market == 'us' and not us_minute_admitted(stamp, minutes, order_window == 'daytime'):
            continue
        key = stamp if native else (stamp - 1) // width * width + width
        if minutes > 1 and stamp % 60:
            raise ValueError('historical_data_unavailable: unproved minute label')
        grouped[key].append(bar)
    result = []
    for key, rows in sorted(grouped.items()):
        # LS start labels become the bucket end, independently of missing rows.
        visible = key if profile['end_label'] else key + width
        if visible > as_of.timestamp():
            continue  # C1: skip the open bucket, preserving every closed bucket.
        time = datetime.fromtimestamp(visible, zone).replace(tzinfo=None)
        if native:
            result.append(rows[0].model_copy(update={'time': time}))
        else:
            result.append(Bar(time=time, open=rows[0].open, high=max(r.high for r in rows),
                              low=min(r.low for r in rows), close=rows[-1].close,
                              volume=sum(r.volume for r in rows)))
    if not result:
        raise ValueError('historical_data_unavailable: no closed minute bars')
    return result


async def project_periods(store, bars, interval, start, end, market):
    """Primary and auxiliary bars consume the same source availability clock."""
    from .auxiliary import visible_rows
    projected = await visible_rows(store, bars, 'self', interval, interval, start, end, market)
    if not projected:
        raise ValueError('SERIES_INPUT_UNAVAILABLE: no closed primary period bars')
    # Daily-frame subscriptions and auxiliary CSVs both use UTC notation.
    return [bar.model_copy(update={'time': datetime.fromtimestamp(stamp, UTC).replace(tzinfo=None)})
            for bar, stamp in projected]
