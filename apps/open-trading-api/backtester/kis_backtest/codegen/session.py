"""Completed-bar session aggregation emitted into the standalone LEAN algorithm."""
import json
from pathlib import Path

FIELDS = frozenset({'open', 'high', 'low', 'close', 'volume', 'value', 'turnover', 'change_pct'})


def _contract_path():
    # Container image ships the byte-synced mirror next to lean_backend; the
    # repo layout keeps the original under contracts/.
    root = Path(__file__).resolve()
    candidates = (root.parents[2] / 'lean_backend/generated_us_session_contract.json',
                  root.parents[3] / 'contracts/us-session-contract.json')
    for path in candidates:
        if path.is_file():
            return path
    raise FileNotFoundError('us session contract not found: ' + ', '.join(map(str, candidates)))


def us_session_window(session):
    """The contract's ET window for ``session``: zone, [open_min, close_min) and the
    minute-of-day at which a bar belongs to the next trading date (1440 = never)."""
    contract = json.loads(_contract_path().read_text())
    definition = contract['projections']['evaluation_sessions'][session]
    rollover = definition['open_min'] if definition['open_trading_date_offset_days'] == -1 else 1440
    return dict(zone=contract['timezone'], open_min=definition['open_min'],
                close_min=definition['close_min'], rollover=rollover)


def us_bar_start_lines(session, interval, indent):
    """Generated code (list of lines) that recovers a US bar's start label from the
    visible ``bar.Time`` (ET) and sets ``minute``, ``inside`` (bar start lies in the
    selected session window) and ``trading_day`` (ET trading date, rolled over)."""
    window = us_session_window(session)
    minutes = int(interval.removesuffix('m'))
    lines = f"""stamp = bar.Time
if stamp.tzinfo is not None:
    stamp = stamp.astimezone(ZoneInfo({window['zone']!r}))
# Bar.Time carries the visible timestamp. Recover the provider start label.
stamp -= timedelta(minutes={minutes})
minute = stamp.hour * 60 + stamp.minute
open_min, close_min = {window['open_min']}, {window['close_min']}
inside = ((minute >= open_min or minute < close_min) if open_min > close_min
          else open_min <= minute < close_min)
trading_day = stamp.date() + timedelta(days=1 if minute >= {window['rollover']} else 0)""".splitlines()
    return [' ' * indent + line for line in lines]


def session_helper(market, session, daily, interval):
    # Reuse the contract's ET trading-day rollover, not a second session schedule.
    rollover = 1440
    zone = 'Asia/Seoul'
    membership = ''
    if market == 'us':
        window = us_session_window(session)
        zone = window['zone']
        rollover = window['rollover']
        if not daily:
            minutes = int(interval.removesuffix('m'))
            membership = f'''
        # Bar.Time carries the visible timestamp. Recover the provider start label.
        stamp -= timedelta(minutes={minutes})
        minute = stamp.hour * 60 + stamp.minute
        open_min, close_min = {window['open_min']}, {window['close_min']}
        inside = ((minute >= open_min or minute < close_min) if open_min > close_min
                  else open_min <= minute < close_min)
        if not inside:
            for field in {tuple(sorted(FIELDS))!r}:
                self.prev_values[symbol]['session.' + field] = prior.get(field) if prior else None
            self.session_values[symbol] = dict(key=None, **{{f: float('nan') for f in {tuple(sorted(FIELDS))!r}}})
            return'''
    return f'''
    def _update_session(self, symbol, bar):
        # CSV Time is market-local for intraday; daily Time is a date label.
        stamp = bar.Time
        if not {daily!r} and stamp.tzinfo is not None:
            stamp = stamp.astimezone(ZoneInfo({zone!r}))
        prior = self.session_values.get(symbol){membership}
        day = stamp.date()
        if not {daily!r} and stamp.hour * 60 + stamp.minute >= {rollover}:
            day += timedelta(days=1)
        key = ({session!r}, day)
        for field in {tuple(sorted(FIELDS))!r}:
            self.prev_values[symbol]['session.' + field] = prior.get(field) if prior else None
        if prior is None or prior['key'] != key:
            current = dict(key=key, open=float(bar.Open), high=float(bar.High),
                           low=float(bar.Low), close=float(bar.Close), volume=float(bar.Volume),
                           value=float(bar.Close) * float(bar.Volume))
        else:
            current = dict(prior)
            current.update(high=max(prior['high'], float(bar.High)), low=min(prior['low'], float(bar.Low)),
                           close=float(bar.Close), volume=prior['volume'] + float(bar.Volume),
                           value=prior['value'] + float(bar.Close) * float(bar.Volume))
        current['turnover'] = current['value']
        current['change_pct'] = ((current['close'] / current['open'] - 1.0) * 100.0
                                 if abs(current['open']) >= 1e-9 else float('nan'))
        self.session_values[symbol] = current
'''
