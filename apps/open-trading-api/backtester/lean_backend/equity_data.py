"""Primary LEAN projection: one algorithm, market clocks/labels as inputs."""
from collections import defaultdict
from contextvars import ContextVar
import json
from pathlib import Path
from datetime import UTC, datetime, timedelta
from zoneinfo import ZoneInfo

from kis_backtest.models.market_data import Bar

INPUTS = {
    'krx': dict(zone='Asia/Seoul', store='krx', market='kr', venue='krx',
                session=None, session_contract=None, end_label=True, grid_divisor=None, name='국내 주식'),
    'us': dict(zone='America/New_York', store='usa', market='us', venue='regular',
               session='regular', session_contract='generated_us_session_contract.json', end_label=False, grid_divisor=60, name='주식'),
}


execution_as_of = ContextVar('equity_execution_as_of', default=None)


def minute_session_window(market):
    profile = INPUTS[market]
    if not profile['session']:
        return None
    contract = json.loads(Path(__file__).with_name(profile['session_contract']).read_text())
    return contract['projections']['evaluation_sessions'][profile['session']]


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


def project_minutes(bars, minutes, market, *, native=False, as_of=None):
    """Aggregate received rows in the existing market grid; never fill gaps."""
    profile = INPUTS[market]
    zone = ZoneInfo(profile['zone'])
    as_of = as_of or execution_as_of.get() or datetime.now(UTC)
    width = minutes * 60

    def epoch(bar):
        return int(bar.time.replace(tzinfo=zone).timestamp())

    window = minute_session_window(market)

    def bucket(stamp):
        if profile['end_label']:
            return (stamp - 1) // width * width + width
        # Native LS bars use its ET grid. 1m backing is allowed only where
        # UTC and ET grids agree in BOTH DST seasons (60 % minutes == 0).
        wall = datetime.fromtimestamp(stamp, zone)
        midnight = wall.replace(hour=0, minute=0, second=0, microsecond=0)
        return int(midnight.timestamp()) + (wall.hour * 3600 + wall.minute * 60) // width * width

    grouped = defaultdict(list)
    previous = None
    for bar in bars:
        stamp = epoch(bar)
        if previous is not None and stamp <= previous:
            raise ValueError('historical_data_unavailable: minute labels not increasing')
        previous = stamp
        key = stamp if native else bucket(stamp)
        if window:
            wall_minute = bar.time.hour * 60 + bar.time.minute
            if native and (wall_minute < window['open_min'] or wall_minute + minutes > window['close_min']):
                raise ValueError('historical_data_unavailable: native minute bar crosses selected session boundary')
            if not window['open_min'] <= wall_minute < window['close_min']:
                continue
        if minutes > 1 and stamp % 60:
            raise ValueError('historical_data_unavailable: unproved minute label')
        grouped[key].append(bar)
    result = []
    for key, rows in sorted(grouped.items()):
        # LS start labels become the bucket end, independently of missing rows.
        visible = key if profile['end_label'] else key + width
        if visible > as_of.timestamp():
            continue  # C1: skip the open bucket, preserving every closed bucket.
        result.append(Bar(time=datetime.fromtimestamp(visible, zone).replace(tzinfo=None),
                          open=rows[0].open, high=max(r.high for r in rows),
                          low=min(r.low for r in rows), close=rows[-1].close,
                          volume=sum(r.volume for r in rows)))
    if not result:
        raise ValueError('historical_data_unavailable: no selected session bars')
    return result


async def project_periods(store, bars, interval, start, end, market):
    """Primary and auxiliary bars consume the same source availability clock."""
    if interval == '1d':
        return bars
    from .auxiliary import visible_rows
    projected = await visible_rows(store, bars, 'self', interval, interval, start, end, market)
    if not projected:
        raise ValueError('SERIES_INPUT_UNAVAILABLE: no closed primary period bars')
    # Daily-frame subscriptions and auxiliary CSVs both use UTC notation.
    return [bar.model_copy(update={'time': datetime.fromtimestamp(stamp, UTC).replace(tzinfo=None)})
            for bar, stamp in projected]
