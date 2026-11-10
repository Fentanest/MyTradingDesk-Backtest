"""Primary LEAN projection: one algorithm, market clocks/labels as inputs."""
from collections import defaultdict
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


def project_minutes(bars, minutes, market, expected, *, native=False):
    """Check populated buckets before aggregation; never fill absent minutes."""
    profile = INPUTS[market]
    zone = ZoneInfo(profile['zone'])
    width = minutes * 60

    def epoch(bar):
        return int(bar.time.replace(tzinfo=zone).timestamp())

    if minutes == 1:
        # Raw rows need no calendar permission; keep the selected session scope.
        if profile['session']:
            contract = json.loads(Path(__file__).with_name(profile['session_contract']).read_text())
            window = contract['projections']['evaluation_sessions'][profile['session']]
            bars = [bar for bar in bars if window['open_min'] <= bar.time.hour * 60 + bar.time.minute < window['close_min']]
        expected = {epoch(bar) for bar in bars}

    def bucket(stamp):
        if profile['end_label']:
            return (stamp - 1) // width * width + width
        # Native LS bars use its ET grid. 1m backing is allowed only where
        # UTC and ET grids agree in BOTH DST seasons (60 % minutes == 0).
        wall = datetime.fromtimestamp(stamp, zone)
        midnight = wall.replace(hour=0, minute=0, second=0, microsecond=0)
        return int(midnight.timestamp()) + (wall.hour * 3600 + wall.minute * 60) // width * width

    required = defaultdict(set)
    for stamp in expected:
        required[bucket(stamp)].add(stamp)
    grouped = defaultdict(list)
    previous = None
    for bar in bars:
        stamp = epoch(bar)
        if previous is not None and stamp <= previous:
            raise ValueError('historical_data_unavailable: minute labels not increasing')
        previous = stamp
        key = stamp if native else bucket(stamp)
        if native:
            if key not in required:
                continue  # other sessions in the same canonical store
        elif stamp not in expected:
            if min(expected) <= stamp <= max(expected):
                raise ValueError('historical_data_unavailable: unproved minute label')
            continue
        grouped[key].append(bar)
    result = []
    for key, rows in sorted(grouped.items()):
        labels = {epoch(bar) for bar in rows}
        if native and not profile['end_label'] and len(required[key]) != minutes:
            raise ValueError('historical_data_unavailable: native minute bar crosses selected session boundary')
        if not native and labels != required[key]:
            raise ValueError(f'historical_data_unavailable: incomplete 1m backing for {minutes}m bucket {key}')
        # All primary readers use availability labels. LS start labels move
        # to the actual final source-minute end, including early closes.
        visible = key if profile['end_label'] else max(required[key]) + 60
        if visible > datetime.now(UTC).timestamp():
            raise ValueError('historical_data_unavailable: minute not closed')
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
