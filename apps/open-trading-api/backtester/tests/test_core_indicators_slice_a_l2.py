"""L2 #77 Slice A: BT LEAN codegen matches the Rust golden vectors (1e-9).

Reference values are the Rust ``indicator_tests.rs`` Slice A goldens on the shared
40-bar fixture (20 five-minute KR bars on day 1, 20 on day 2).
"""
from __future__ import annotations

import math
import textwrap
from datetime import datetime, timedelta
from types import SimpleNamespace

import pytest

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.minute_defs import SessionVWAP
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.core.indicator import INDICATOR_REGISTRY
from kis_backtest.dsl.helpers import BB
from kis_backtest.file.loader import StrategyFileLoader

EPS = 1e-9
N = 40


def _bars():
    close = [100.0 + i * 0.75 + ((i % 7) - 3.0) * 1.4 for i in range(N)]
    high = [c + 1.5 + (i % 5) * 0.4 for i, c in enumerate(close)]
    low = [c - 1.2 - (i % 4) * 0.3 for i, c in enumerate(close)]
    volume = [1000.0 + i * 50.0 for i in range(N)]
    return high, low, close, volume


def _stamp(i: int) -> datetime:
    day = datetime(2026, 12, 7 if i < 20 else 8, 9, 0)
    return day + timedelta(minutes=5 * (i % 20))


def _bar(i: int):
    high, low, close, volume = _bars()
    return SimpleNamespace(
        Time=_stamp(i), Open=close[i], High=high[i], Low=low[i], Close=close[i], Volume=volume[i]
    )


YAML_TMPL = '''version: "1.0"
metadata:
  name: slice a
strategy:
  id: slice_a
  category: swing
  indicators:
    - id: {ind}
      alias: ind_1
      params: {params}
  entry:
    logic: AND
    conditions:
      - indicator: ind_1
{out_line}        operator: greater_than
        compare_to: 0
  exit:
    logic: OR
    conditions:
      - indicator: ind_1
{out_line}        operator: less_than
        compare_to: -1000000
'''


def _code(ind: str, params: str = "{}", output: str | None = None,
          interval: str = "1d", market: str = "krx") -> str:
    out_line = f"        indicator_output: {output}\n" if output else ""
    schema = StrategyFileLoader.load_schema_with_params(
        YAML_TMPL.format(ind=ind, params=params, out_line=out_line), {}
    )
    currency = "USD" if market == "us" else "KRW"
    return LeanCodeGenerator(
        schema, CodeGenConfig(market=market, interval=interval, currency=currency)
    ).generate(["005930"], "2026-01-01", "2026-03-31")


def _block(code: str, marker: str, width: int = 14) -> str:
    """Generated update block that starts at the comment containing ``marker``."""
    lines = code.split("\n")
    start = next(i for i, line in enumerate(lines) if marker in line)
    block = [lines[start]]
    for line in lines[start + 1:]:
        stripped = line.strip()
        if not stripped or (len(line) - len(line.lstrip()) <= 12 and stripped.startswith("#")):
            break
        block.append(line)
    return textwrap.dedent("\n".join(block))


def _run_per_bar(src: str, alias: str, init: dict) -> list[float]:
    store = {"005930": dict(init)}
    owner = SimpleNamespace(indicators=store, prev_values={"005930": {}})
    out = []
    for i in range(N):
        bar = _bar(i)
        ns = {"self": owner, "symbol": "005930", "bar": bar, "price": bar.Close,
              "math": math, "__builtins__": __builtins__}
        exec(src, ns)  # noqa: S102 - generated strategy snippet under test
        out.append(store["005930"][alias])
    return out


# ── session_vwap ──────────────────────────────────────────────────────────────
def _feed(ind: SessionVWAP, count: int = N) -> list[float]:
    values = []
    for i in range(count):
        ind.Update(_bar(i))
        values.append(ind.Current.Value)
    return values


def test_session_vwap_kr_two_day_reset_matches_rust_golden() -> None:
    v = _feed(SessionVWAP(False, 0))
    assert abs(v[0] - 95.9) < EPS
    assert abs(v[19] - 108.10638418079097) < EPS
    assert abs(v[20] - 119.3) < EPS  # day 2 restarts from its own typical price
    assert abs(v[39] - 122.70831649831649) < EPS


def test_session_vwap_us_rolls_at_20_00_et_and_zero_volume_is_nan() -> None:
    def bar(h, m, day, high, low, close, vol):
        return SimpleNamespace(Time=datetime(2026, 12, day, h, m), High=high, Low=low,
                               Close=close, Volume=vol)

    ind = SessionVWAP(True, 0)
    ind.Update(bar(19, 50, 7, 12.0, 8.0, 10.0, 100.0))
    ind.Update(bar(19, 55, 7, 14.0, 10.0, 12.0, 100.0))
    assert abs(ind.Current.Value - 11.0) < EPS
    ind.Update(bar(20, 0, 7, 21.0, 19.0, 20.0, 50.0))
    assert abs(ind.Current.Value - 20.0) < EPS  # 20:00 ET is the next trading day
    ind.Update(bar(9, 30, 8, 31.0, 29.0, 30.0, 0.0))
    assert abs(ind.Current.Value - 20.0) < EPS
    zero = SessionVWAP(True, 0)
    zero.Update(bar(9, 30, 8, 6.0, 4.0, 5.0, 0.0))
    assert math.isnan(zero.Current.Value)


@pytest.mark.parametrize("interval,market,shift", [("5m", "krx", 0), ("1d", "krx", 0), ("5m", "us", 5)])
def test_session_vwap_codegen_embeds_class_and_initialises_it(interval, market, shift) -> None:
    code = _code("session_vwap", interval=interval, market=market)
    assert "class SessionVWAP" in code
    us = "True" if market == "us" else "False"
    assert f"SessionVWAP({us}, {shift})" in code
    assert INDICATOR_REGISTRY["session_vwap"].value_template == "{name}.Current.Value"


# ── stochastic (Slow %K, free %D) ─────────────────────────────────────────────
def test_stochastic_smooth_k_codegen_and_backward_compatible_default() -> None:
    init, warmup = IndicatorValidator.get_lean_init_code(
        "stochastic", {"k_period": 14, "d_period": 5, "smooth_k": 3}, "s"
    )
    assert init == "s = Stochastic(14, 3, 5)"
    assert warmup == 14 + 3 - 1 + 5
    default_init, default_warmup = IndicatorValidator.get_lean_init_code(
        "stochastic", {"k_period": 14, "d_period": 3}, "s"
    )
    assert default_init == "s = Stochastic(14, 1, 3)"
    assert default_warmup == 17
    assert "Stochastic(14, 3, 5)" in _code("stochastic", "{k_period: 14, d_period: 5, smooth_k: 3}", "d")


# ── bollinger alias + %B / bandwidth ──────────────────────────────────────────
def test_bb_alias_separates_std_and_stays_backward_compatible() -> None:
    assert BB(20, 2.0).upper.alias == "bb_20"
    assert BB(20, 2).lower.alias == "bb_20"
    a, b = BB(20, 1.5), BB(20, 2.5)
    assert a.upper.alias == "bb_20_1_5" and b.upper.alias == "bb_20_2_5"
    assert a.upper.alias != b.upper.alias
    assert a.percent_b.output == "percent_b" and a.bandwidth.output == "bandwidth"
    assert a.bandwidth.alias == a.upper.alias


def _bb_stub(close: list[float], i: int, period: int = 20, k: float = 2.0):
    window = close[i - period + 1:i + 1]
    mean = sum(window) / period
    sd = math.sqrt(sum((x - mean) ** 2 for x in window) / period)
    value = lambda v: SimpleNamespace(Current=SimpleNamespace(Value=v))  # noqa: E731
    return SimpleNamespace(UpperBand=value(mean + k * sd), LowerBand=value(mean - k * sd),
                           MiddleBand=value(mean), Price=value(close[i]))


def _eval_output(output: str, stub) -> float:
    template = INDICATOR_REGISTRY["bollinger"].outputs[output]
    return eval(template.replace("{name}", "stub"), {"stub": stub})  # noqa: S307


def test_bollinger_percent_b_and_bandwidth_match_rust_golden() -> None:
    _, _, close, _ = _bars()
    s19, s39 = _bb_stub(close, 19), _bb_stub(close, 39)
    assert abs(_eval_output("percent_b", s19) - 0.9512946151357584) < EPS
    assert abs(_eval_output("percent_b", s39) - 0.9206229402517048) < EPS
    assert abs(_eval_output("bandwidth", s19) - 21.00511004851933) < EPS
    assert abs(_eval_output("bandwidth", s39) - 16.88764852597174) < EPS
    flat = _bb_stub([10.0] * 25, 24)
    assert math.isnan(_eval_output("percent_b", flat))
    assert abs(_eval_output("bandwidth", flat)) < EPS
    assert math.isnan(_eval_output("bandwidth", _bb_stub([0.0] * 25, 24)))
    code = _code("bollinger", "{period: 20, std: 2.0}", "percent_b")
    assert "UpperBand.Current.Value" in code and "Price.Current.Value" in code


# ── supertrend direction ──────────────────────────────────────────────────────
ST_VALUE = {
    9: 120.805, 25: 120.805, 26: 107.69717907921529, 27: 110.02746117129377,
    32: 111.16901554703726, 39: 115.60635505219973,
}


def test_supertrend_direction_codegen_matches_rust_sign_and_keeps_tie_state() -> None:
    code = _code("supertrend", "{period: 10, multiplier: 3.0}", "direction")
    assert "ind_1__dir" in code
    lines = code.split("\n")
    start = next(i for i, line in enumerate(lines) if line.strip().startswith("if self.indicators[symbol]['ind_1'].IsReady:"))
    src = textwrap.dedent("\n".join(lines[start:start + 8]))
    _, _, close, _ = _bars()
    # Rust golden values: -1 on bars 9..25 (line above close), +1 from bar 26 on.
    expect = {9: -1.0, 25: -1.0, 26: 1.0, 39: 1.0}
    for i, direction in expect.items():
        st = SimpleNamespace(IsReady=True, Current=SimpleNamespace(Value=ST_VALUE[i]))
        owner = SimpleNamespace(indicators={"005930": {"ind_1": st}})
        ns = {"self": owner, "symbol": "005930", "price": close[i], "bar": SimpleNamespace(Close=close[i]),
              "__builtins__": __builtins__}
        exec(src, ns)  # noqa: S102
        got = next(v for k, v in ns.items() if k.endswith("ind_1_direction") or k == "ind_1_direction")
        assert got == direction, (i, got)
    # tie keeps the previous direction; not ready -> NaN
    st = SimpleNamespace(IsReady=True, Current=SimpleNamespace(Value=close[26]))
    owner = SimpleNamespace(indicators={"005930": {"ind_1": st, "ind_1__dir": -1.0}})
    ns = {"self": owner, "symbol": "005930", "price": close[26], "bar": SimpleNamespace(Close=close[26]),
          "__builtins__": __builtins__}
    exec(src, ns)  # noqa: S102
    assert owner.indicators["005930"]["ind_1__dir"] == -1.0
    st.IsReady = False
    exec(src, ns)  # noqa: S102
    assert math.isnan(next(v for k, v in ns.items() if k.endswith("ind_1_direction")))


# ── volume_ema / turnover ─────────────────────────────────────────────────────
def test_volume_ema_codegen_matches_rust_golden() -> None:
    code = _code("volume_ema", "{period: 10}")
    src = _block(code, "# volume_ema")
    values = _run_per_bar(src, "ind_1", {"ind_1": float("nan"), "ind_1__volumes": []})
    assert math.isnan(values[8])
    assert abs(values[9] - 1225.0) < EPS
    assert abs(values[39] - 2725.0) < EPS


def test_turnover_codegen_matches_rust_golden() -> None:
    one = _run_per_bar(_block(_code("turnover", "{period: 1}"), "# turnover"), "ind_1",
                       {"ind_1": float("nan"), "ind_1__volumes": []})
    assert abs(one[0] - 95800.0) < EPS and abs(one[39] - 385417.5) < EPS
    five = _run_per_bar(_block(_code("turnover", "{period: 5}"), "# turnover"), "ind_1",
                        {"ind_1": float("nan"), "ind_1__volumes": []})
    assert math.isnan(five[3])
    assert abs(five[4] - 110325.0) < EPS and abs(five[39] - 360312.5) < EPS
    assert INDICATOR_REGISTRY["volume_ema"].params == ["period"]
    assert IndicatorValidator.resolve_params("turnover", {})["period"] == 1


@pytest.mark.parametrize("ind,params,output,interval", [
    ("session_vwap", "{}", None, "5m"),
    ("session_vwap", "{}", None, "1d"),
    ("volume_ema", "{period: 10}", None, "1d"),
    ("turnover", "{period: 5}", None, "5m"),
    ("supertrend", "{period: 10, multiplier: 3.0}", "direction", "1d"),
    ("bollinger", "{period: 20, std: 1.5}", "bandwidth", "1d"),
    ("stochastic", "{k_period: 14, d_period: 2, smooth_k: 3}", "k", "1d"),
])
def test_generated_strategy_compiles(ind, params, output, interval) -> None:
    compile(_code(ind, params, output, interval=interval), "<generated>", "exec")
