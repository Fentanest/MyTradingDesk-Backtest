"""Rust BT <-> LEAN generated Python agreement for minute obv/divergence/higher_tf (BT #108).

The golden digests come from ``core-engine-rust`` (test
``minute_definitions_match_the_cross_engine_golden_fixture``); the Python
definitions are the module the LEAN generator embeds in the algorithm.
"""
import hashlib
import json
import math
import struct
from datetime import UTC, datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest

from kis_backtest.codegen import minute_defs as m

FIXTURE = Path(__file__).resolve().parents[1] / "../contracts/fixtures/minute-reproducibility-v1.json"
NAN = float("nan")


def _digest(values):
    out = bytearray()
    for v in values:
        out += struct.pack("<Q", 0x7FF8000000000000) if v != v else struct.pack("<d", v)
    return hashlib.sha256(bytes(out)).hexdigest()


def _bars(doc, zone):
    tz = ZoneInfo(zone)
    for i, ts in enumerate(doc["ts"]):
        stamp = datetime.fromtimestamp(ts, UTC).astimezone(tz).replace(tzinfo=None)
        yield stamp, doc["high"][i], doc["low"][i], doc["close"][i], doc["volume"][i]


def _run(name, params, doc, us):
    zone = "America/New_York" if us else "Asia/Seoul"
    out = []
    if name == "obv":
        # LEAN US minute bars are END-labelled (equity_data.py); the fixture holds start labels.
        shift = 1 if us else 0
        obv = m.SessionOBV(us, shift)
        for stamp, _h, _l, close, volume in _bars(doc, zone):
            obv.Update(SimpleNamespace(Time=stamp + timedelta(minutes=shift), Close=close, Volume=volume))
            out.append(obv.Current.Value)
        return out
    if name.startswith("higher_tf"):
        group = int(params[0])
        if name == "higher_tf_ema":
            period = int(params[1])
            state = m.MinuteHigherTf(us, group, m.mtd_higher_tf_ema_window(period), 1 if us else 0)
        else:
            period, lookback = int(params[1]), int(params[2])
            state = m.MinuteHigherTf(us, group, m.mtd_higher_tf_rsi_window(period, lookback), 1 if us else 0)
        value = NAN
        for stamp, _h, _l, close, _v in _bars(doc, zone):
            if state.update(stamp + timedelta(minutes=1 if us else 0), close):
                if name == "higher_tf_ema":
                    value = m.mtd_higher_tf_ema(state, period)
                else:
                    bull, bear = m.mtd_higher_tf_rsi_regime(state, period, lookback, params[3], params[3])
                    value = bull if name.endswith("bull") else bear
            out.append(value)
        return out
    bullish = name.endswith("bull")
    if name.startswith("macd"):
        fast, slow, signal, span, lookback = (int(p) for p in params)
        window = m.mtd_macd_window(fast, slow, span, lookback)
    elif name.startswith("rsi"):
        period, span, lookback = (int(p) for p in params)
        window = m.mtd_rsi_window(period, span, lookback)
    else:
        k, d, span, lookback = (int(p) for p in params)
        window = m.mtd_stochastic_window(k, d, span, lookback)
    highs, lows, closes = [], [], []
    for _stamp, high, low, close, _v in _bars(doc, zone):
        for buf, v in ((highs, high), (lows, low), (closes, close)):
            buf.append(v)
            if len(buf) > window:
                buf.pop(0)
        if len(closes) < window:
            out.append(NAN)
            continue
        if name.startswith("macd"):
            pair = m.mtd_macd_divergence(closes, fast, slow, signal, span, lookback)
        elif name.startswith("rsi"):
            pair = m.mtd_rsi_divergence(closes, period, span, lookback)
        else:
            pair = m.mtd_stochastic_divergence(highs, lows, closes, k, d, span, lookback)
        out.append(pair[0] if bullish else pair[1])
    return out


def _cases():
    doc = json.loads(FIXTURE.read_text())
    for market, body in doc.items():
        for case in body["cases"]:
            yield pytest.param(market, body, case, id=f"{market}-{case['name']}-{case['params']}")


@pytest.mark.parametrize("market,body,case", list(_cases()))
def test_python_definition_matches_rust_digest(market, body, case):
    values = _run(case["name"], case["params"], body, market == "us")
    assert sum(1 for v in values if math.isfinite(v)) == case["finite"]
    assert _digest(values) == case["sha256"]


def test_convergence_constants_match_rust_rule_table():
    assert m.mtd_wilder_convergence(14) == 202
    assert m.mtd_ema_convergence(26) == 206
    assert m.mtd_rsi_window(14, 3, 20) == 225
    assert m.mtd_higher_tf_ema_window(20) == 60


@pytest.mark.parametrize("width", [1, 5])
def test_us_end_label_20_00_stays_in_the_same_trading_day(width):
    """LEAN US bars are end-labelled: the last after-hours bar (19:59-20:00) arrives as 20:00."""
    last = datetime(2026, 7, 1, 20, 0)  # 2026-07-01 is ordinal 182
    start = last - timedelta(minutes=width)
    assert m.mtd_session_key(start, True) == (2026, 182)
    assert m.mtd_session_key(last, True) == (2026, 183), "an unshifted end label rolls a bar early"
    assert m.mtd_session_key(last, True, width) == (2026, 182)
    obv = m.SessionOBV(True, width)
    for i, close in enumerate([10.0, 11.0, 12.0]):
        label = last - timedelta(minutes=width * (2 - i))  # the third bar is the 20:00 end label
        obv.Update(SimpleNamespace(Time=label, Close=close, Volume=100.0))
    assert obv.Current.Value == 200.0, "the 20:00 bar must not reset OBV"
    # the next trading day's first bar (04:00 start, 04:0x end label) does reset
    obv.Update(SimpleNamespace(Time=datetime(2026, 7, 2, 4, 0) + timedelta(minutes=width), Close=13.0, Volume=100.0))
    assert obv.Current.Value == 0.0
