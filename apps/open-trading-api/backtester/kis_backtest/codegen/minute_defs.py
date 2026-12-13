"""Minute (intraday) indicator definitions shared with the Rust engine (BT #108).

The generated LEAN algorithm embeds the source of this module verbatim, so it
must stay self-contained (only ``math``). Every function mirrors the Rust
implementation in ``core-engine-rust/src/indicators.rs`` operation for
operation (same seeding, same summation order, no ``sum()`` — Python 3.12's
compensated ``sum`` would differ from a plain left-to-right float fold), which
is what makes a 5,000-bar BT run and a 2,048-bar live window bit-identical.

Definitions (minute series only; daily and above keep the LEAN built-ins):

* ``SessionOBV`` resets to 0.0 on the first bar of every market-local trading day.
* ``*_divergence`` re-seeds its oscillator from the fixed window of the last
  ``W`` bars at every bar and searches pivots only up to ``i - pivot_span``.
* ``higher_tf_*`` groups bars per trading day, discards the first (possibly
  partial) session, and re-seeds from the fixed window of the last ``W_htf``
  completed higher bars.
"""
import math
from datetime import timedelta

_NAN = float("nan")
_LN_1E6 = 13.815510557964274


def mtd_wilder_convergence(period):
    if period <= 1:
        return period + 1
    return int(math.ceil(_LN_1E6 / -math.log(1.0 - 1.0 / period))) + period + 1


def mtd_ema_convergence(period):
    if period <= 1:
        return period
    alpha = 2.0 / (period + 1.0)
    return int(math.ceil(_LN_1E6 / -math.log(1.0 - alpha))) + period


def mtd_higher_tf_ema_window(period):
    return period * 3


def mtd_higher_tf_rsi_window(period, lookback):
    return period * 4 + lookback


def mtd_stochastic_window(k_period, d_period, pivot_span, lookback):
    return lookback + pivot_span + (k_period + d_period - 1)


def mtd_rsi_window(period, pivot_span, lookback):
    return mtd_wilder_convergence(period) + lookback + pivot_span


def mtd_macd_window(fast, slow, pivot_span, lookback):
    return mtd_ema_convergence(max(fast, slow)) + lookback + pivot_span


def mtd_session_key(stamp, us, shift_minutes=0):
    """(year, ordinal) of the market-local trading day of a naive local datetime.

    ``shift_minutes`` converts an interval-END label to the interval START that
    the Rust engine keys on: LEAN US minute bars are end-labelled (the last
    after-hours bar 19:59-20:00 arrives as 20:00, which would already belong to
    the next trading day). KR is end-labelled in both engines: pass 0.
    """
    if shift_minutes:
        stamp = stamp - timedelta(minutes=shift_minutes)
    day = stamp.date()
    if us and stamp.hour >= 20:
        day = day + timedelta(days=1)
    return (day.year, day.timetuple().tm_yday)


def mtd_ema(values, period):
    n = len(values)
    out = [_NAN] * n
    if period == 0 or period > n:
        return out
    k = 2.0 / (period + 1.0)
    seed = 0.0
    for i in range(period):
        seed += values[i]
    out[period - 1] = seed / period
    for i in range(period, n):
        out[i] = values[i] * k + out[i - 1] * (1.0 - k)
    return out


def mtd_rsi(values, period):
    n = len(values)
    out = [_NAN] * n
    if period == 0 or n <= period:
        return out
    gain = 0.0
    loss = 0.0
    for i in range(1, period + 1):
        d = values[i] - values[i - 1]
        if d >= 0.0:
            gain += d
        else:
            loss -= d
    avg_g = gain / period
    avg_l = loss / period
    out[period] = 100.0 if avg_l == 0.0 else 100.0 - 100.0 / (1.0 + avg_g / avg_l)
    decay = period - 1.0
    previous = values[period]
    for i in range(period + 1, n):
        current = values[i]
        d = current - previous
        previous = current
        if d > 0.0:
            avg_g = (avg_g * decay + d) / period
            avg_l = (avg_l * decay + 0.0) / period
        elif d < 0.0:
            avg_g = (avg_g * decay + 0.0) / period
            avg_l = (avg_l * decay + -d) / period
        else:
            avg_g = (avg_g * decay + 0.0) / period
            avg_l = (avg_l * decay + 0.0) / period
        out[i] = 100.0 if avg_l == 0.0 else 100.0 - 100.0 / (1.0 + avg_g / avg_l)
    return out


def mtd_macd_line(values, fast, slow):
    efast = mtd_ema(values, fast)
    eslow = mtd_ema(values, slow)
    return [
        (efast[i] - eslow[i]) if (efast[i] == efast[i] and eslow[i] == eslow[i]) else _NAN
        for i in range(len(values))
    ]


def mtd_stochastic_d(highs, lows, closes, k_period, d_period):
    """%K as the Rust ``stoch`` and %D as a direct per-window sum."""
    n = len(closes)
    k = [_NAN] * n
    d = [_NAN] * n
    if k_period == 0 or d_period == 0 or k_period > n:
        return d
    for i in range(k_period - 1, n):
        hh = max(highs[i + 1 - k_period:i + 1])
        ll = min(lows[i + 1 - k_period:i + 1])
        rng = hh - ll
        k[i] = 50.0 if rng == 0.0 else (closes[i] - ll) / rng * 100.0
    if n + 1 < k_period + d_period:
        return d
    for i in range(k_period + d_period - 2, n):
        total = 0.0
        for j in range(i + 1 - d_period, i + 1):
            total += k[j]
        d[i] = total / d_period
    return d


def _pivot_low(values, index, span):
    if index < span or index + span >= len(values):
        return False
    center = values[index]
    if center != center:
        return False
    for offset in range(index - span, index + span + 1):
        if offset == index:
            continue
        value = values[offset]
        if value != value or value <= center:
            return False
    return True


def _pivot_high(values, index, span):
    if index < span or index + span >= len(values):
        return False
    center = values[index]
    if center != center:
        return False
    for offset in range(index - span, index + span + 1):
        if offset == index:
            continue
        value = values[offset]
        if value != value or value >= center:
            return False
    return True


def mtd_divergence(prices, line, pivot_span, lookback, require_finite_line):
    """(bull, bear) at the last bar of a window; ``prices``/``line`` are the window.

    Only the two latest pivots matter, so pivots are searched from the newest
    candidate backwards and the scan stops at the second hit (same pair the Rust
    ascending scan ends with).
    """
    window = len(prices)
    rel_i = window - 1
    if window == 0 or lookback > window or rel_i < pivot_span:
        return (_NAN, _NAN)
    start = rel_i + 1 - lookback
    if require_finite_line:
        for v in line[start:rel_i + 1]:
            if not math.isfinite(v):
                return (_NAN, _NAN)
    result = []
    for bullish in (True, False):
        found = []
        index = rel_i - pivot_span
        while index >= start and len(found) < 2:
            hit = _pivot_low(prices, index, pivot_span) if bullish else _pivot_high(prices, index, pivot_span)
            if hit and line[index] == line[index]:
                found.append(index)
            index -= 1
        if len(found) < 2:
            result.append(0.0)
            continue
        right, left = found[0], found[1]
        if bullish:
            hit = prices[right] < prices[left] and line[right] > line[left]
        else:
            hit = prices[right] > prices[left] and line[right] < line[left]
        result.append(1.0 if hit else 0.0)
    return (result[0], result[1])


def mtd_macd_divergence(closes, fast, slow, signal, pivot_span, lookback):
    """closes: the last ``mtd_macd_window`` closes (caller keeps the buffer)."""
    del signal  # the divergence compares the MACD line only
    return mtd_divergence(closes, mtd_macd_line(closes, fast, slow), pivot_span, lookback, True)


def mtd_rsi_divergence(closes, period, pivot_span, lookback):
    return mtd_divergence(closes, mtd_rsi(closes, period), pivot_span, lookback, False)


def mtd_stochastic_divergence(highs, lows, closes, k_period, d_period, pivot_span, lookback):
    return mtd_divergence(
        closes, mtd_stochastic_d(highs, lows, closes, k_period, d_period), pivot_span, lookback, False
    )


class SessionOBV:
    """OBV that restarts at 0.0 on the first bar of each trading day."""

    class _Current:
        Value = _NAN

    def __init__(self, us, shift_minutes=0):
        self._us = us
        self._shift = shift_minutes
        self._day = None
        self._previous_close = None
        self._value = _NAN
        self.Current = SessionOBV._Current()

    @property
    def IsReady(self):
        return self._value == self._value

    def Update(self, bar):
        key = mtd_session_key(bar.Time, self._us, self._shift)
        close = float(bar.Close)
        volume = float(bar.Volume)
        if self._previous_close is None or key != self._day:
            self._day = key
            self._value = 0.0
        elif close > self._previous_close:
            self._value = self._value + volume
        elif close < self._previous_close:
            self._value = self._value + (-volume)
        self._previous_close = close
        self.Current.Value = self._value
        return True


class SessionVWAP:
    """VWAP of the typical price that restarts on the first bar of each trading day."""

    class _Current:
        Value = _NAN

    def __init__(self, us, shift_minutes=0):
        self._us = us
        self._shift = shift_minutes
        self._day = None
        self._cum_pv = 0.0
        self._cum_vol = 0.0
        self.Current = SessionVWAP._Current()

    @property
    def IsReady(self):
        return self.Current.Value == self.Current.Value

    def Update(self, bar):
        key = mtd_session_key(bar.Time, self._us, self._shift)
        if self._day is None or key != self._day:
            self._day = key
            self._cum_pv = 0.0
            self._cum_vol = 0.0
        typical = (float(bar.High) + float(bar.Low) + float(bar.Close)) / 3.0
        volume = float(bar.Volume)
        self._cum_pv += typical * volume
        self._cum_vol += volume
        if self._cum_vol > 2.220446049250313e-16:
            self.Current.Value = self._cum_pv / self._cum_vol
        else:
            self.Current.Value = _NAN
        return True


class MinuteHigherTf:
    """Completed higher bars of the trading days after the first; fixed-window re-seed."""

    def __init__(self, us, group_bars, window, shift_minutes=0):
        self._us = us
        self._shift = shift_minutes
        self._group = group_bars
        self._window = window
        self._day = None
        self._first_run = True
        self._count = 0
        self.closes = []
        self.completed = False

    def update(self, stamp, close):
        """Feed one base bar; True when this bar completes a higher bar."""
        key = mtd_session_key(stamp, self._us, self._shift)
        if self._day is None:
            self._day = key
        elif key != self._day:
            self._day = key
            self._first_run = False
            self._count = 0
        if self._first_run:
            return False
        self._count += 1
        if self._count == self._group:
            self.closes.append(close)
            if len(self.closes) > self._window:
                self.closes.pop(0)
            self._count = 0
            return True
        return False

    def ready(self):
        return len(self.closes) >= self._window


def mtd_higher_tf_ema(state, period):
    if not state.ready():
        return _NAN
    series = mtd_ema(state.closes, period)
    return series[-1]


def mtd_higher_tf_rsi_regime(state, period, lookback, bull_floor, bear_ceiling):
    if not state.ready():
        return (_NAN, _NAN)
    rsi = mtd_rsi(state.closes, period)
    tail = rsi[len(rsi) - lookback:]
    for v in tail:
        if v != v:
            return (_NAN, _NAN)
    low = tail[0]
    high = tail[0]
    for v in tail:
        low = v if v < low else low
        high = v if v > high else high
    return (1.0 if low >= bull_floor else 0.0, 1.0 if high <= bear_ceiling else 0.0)
