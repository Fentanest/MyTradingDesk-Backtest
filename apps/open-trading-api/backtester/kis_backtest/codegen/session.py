"""Completed-bar session aggregation emitted into the standalone LEAN algorithm."""
import json
from pathlib import Path

FIELDS = frozenset({'open', 'high', 'low', 'close', 'volume', 'value', 'turnover', 'change_pct'})


def session_helper(market, session, daily):
    # Reuse the contract's ET trading-day rollover, not a second session schedule.
    rollover = 1440
    zone = 'Asia/Seoul'
    window = None
    if market == 'us':
        contract = json.loads((Path(__file__).resolve().parents[3] / 'contracts/us-session-contract.json').read_text())
        zone = contract['timezone']
        definition = contract['projections']['evaluation_sessions'][session]
        if definition['open_trading_date_offset_days'] == -1:
            rollover = definition['open_min']
        window = (definition['open_min'], definition['close_min'])
    return f'''
    def _update_session(self, symbol, bar):
        # CSV Time is market-local for intraday; daily Time is a date label.
        stamp = bar.Time
        if not {daily!r} and stamp.tzinfo is not None:
            stamp = stamp.astimezone(ZoneInfo({zone!r}))
        day = stamp.date()
        prior = self.session_values.get(symbol)
        if not {daily!r} and {window!r} is not None:
            # CSV Time is the bar's visible (end) clock: a bar belongs to the selected
            # session when start in [open, close), i.e. visible in (open, close].
            minute = stamp.hour * 60 + stamp.minute or 1440
            open_min, close_min = {window!r}
            inside = ((minute > open_min or minute <= close_min) if open_min > close_min
                      else open_min < minute <= close_min)
            if not inside:
                for field in {tuple(sorted(FIELDS))!r}:
                    self.prev_values[symbol]['session.' + field] = prior.get(field) if prior else None
                self.session_values[symbol] = dict(key=None, **{{f: float('nan') for f in {tuple(sorted(FIELDS))!r}}})
                return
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
