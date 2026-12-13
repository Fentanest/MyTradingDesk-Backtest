"""BT #77 Slice B: indicator param fail-closed validation + `source` chaining (LEAN codegen)."""
from __future__ import annotations

import math
import textwrap
from decimal import Decimal
from types import SimpleNamespace

import pytest
import yaml

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.core.indicator import INDICATOR_REGISTRY
from kis_backtest.file.loader import StrategyFileLoader

SOURCE_IDS = ("sma", "ema", "dema", "tema", "hma", "kama", "alma", "lwma", "trima", "t3",
              "zlema", "wma", "vidya", "rsi", "roc", "momentum", "std", "variance", "bollinger")


def _bars():
    out = []
    for i in range(40):
        close = 100.0 + i * 0.5 + (i % 5) * 0.8
        out.append(dict(close=close, high=close + 1.2, low=close - 0.9, open=close - 0.2,
                        volume=1000.0 + (i % 7) * 500.0))
    return out


# ---- B1: fail-closed parameter validation ---------------------------------------------------

@pytest.mark.parametrize("params,code", [
    ({"peroid": 20}, "UNKNOWN_EXECUTION_KEY"),
    ({"period": "abc"}, "INDICATOR_PARAMETER_INVALID"),
    ({"period": True}, "INDICATOR_PARAMETER_INVALID"),
    ({"period": None}, "INDICATOR_PARAMETER_INVALID"),
    ({"period": 20, "source": ""}, "INDICATOR_PARAMETER_INVALID"),
])
def test_validator_rejects_typos_and_bad_types(params, code):
    result = IndicatorValidator.validate("sma", params)
    assert not result.is_valid
    assert any(code in error.message and "'sma'" in error.message for error in result.errors), result.errors


def test_validator_accepts_source_on_exactly_the_nineteen_single_series_indicators():
    for indicator_id in SOURCE_IDS:
        info = INDICATOR_REGISTRY[indicator_id]
        params = {name: 10 for name in info.params}
        assert IndicatorValidator.validate(indicator_id, {**params, "source": "hlc3"}).is_valid, indicator_id
    atr = IndicatorValidator.validate("atr", {"period": 14, "source": "close"})
    assert not atr.is_valid and "UNKNOWN_EXECUTION_KEY" in atr.errors[0].message


def test_validator_keeps_branch_only_keys_valid():
    assert IndicatorValidator.validate("rsi_regime", {"period": 14, "lookback_bars": 10, "bear_ceiling": 55}).is_valid


# ---- B2: source graph + codegen -------------------------------------------------------------

def _doc(indicators: str, entry: str) -> str:
    return (f'version: "1.1"\nmetadata: {{name: sb}}\nstrategy:\n  id: sb\n  indicators:\n{indicators}'
            f"  entry:\n    logic: AND\n    conditions:\n      - {{indicator: {entry}, operator: greater_than, value: -1000000}}\n"
            "  exit:\n    logic: OR\n    conditions:\n      - {indicator: " + entry + ", operator: less_than, value: -2000000}\n")


def _generate(text: str) -> str:
    schema = StrategyFileLoader.load_schema_with_params(text, {})
    return LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1d", currency="KRW")
                             ).generate(["005930"], "2026-01-01", "2026-03-31")


def test_unknown_source_and_cycles_are_rejected():
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_INVALID"):
        _generate(_doc("    - {id: ema, alias: e, params: {period: 9, source: nonexistent}}\n", "e"))
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_CYCLE"):
        _generate(_doc("    - {id: ema, alias: a, params: {period: 9, source: a}}\n", "a"))
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_CYCLE.*a -> b -> a"):
        _generate(_doc("    - {id: ema, alias: a, params: {period: 9, source: b}}\n"
                       "    - {id: sma, alias: b, params: {period: 9, source: a}}\n", "a"))


def test_child_listed_before_parent_is_ordered_after_it_and_warmup_accumulates():
    code = _generate(_doc("    - {id: sma, alias: s9, params: {period: 9, source: rsi14}}\n"
                          "    - {id: rsi, alias: rsi14, params: {period: 14}}\n", "s9"))
    assert code.index("self.indicators[symbol]['rsi14'] = Relative") < code.index("self.indicators[symbol]['s9'] = Simple")
    update = code[code.index("# source 입력 지표 업데이트"):]
    assert update.index("'rsi14'].Current.Value") < update.index("['s9'].Update(")
    assert "'s9'" not in code[code.index("# Decimal-only"):code.index("# source 입력 지표 업데이트")]


def test_parent_and_child_must_share_a_series():
    text = _doc("    - {id: rsi, alias: rsi14, params: {period: 14}}\n"
                "    - {id: ema, alias: e, params: {period: 9, source: rsi14}}\n", "e")
    document = yaml.safe_load(text)
    document["strategy"]["entry"]["conditions"][0]["series_timeframe"] = "1w"
    document["strategy"]["exit"]["conditions"][0]["indicator"] = "rsi14"
    document["strategy"]["exit"]["conditions"][0]["series_timeframe"] = "1d"  # parent explicitly elsewhere
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_INVALID"):
        _generate(yaml.safe_dump(document))


# ---- 40-bar golden: run the *generated* update block against LEAN-semantics fakes -----------

class _Value:
    def __init__(self, value=0.0):
        self.Current = SimpleNamespace(Value=value)


class _Ind:
    ready_after = 1

    def __init__(self, period):
        self.period = period
        self.n = 0
        self.Current = SimpleNamespace(Value=0.0)

    @property
    def IsReady(self):
        return self.n >= self.ready_after


class _Sma(_Ind):
    def __init__(self, period):
        super().__init__(period)
        self.ready_after = period
        self.window = []

    def Update(self, _time, value):
        self.window = (self.window + [float(value)])[-self.period:]
        self.n += 1
        if len(self.window) == self.period:
            self.Current.Value = sum(self.window) / self.period


class _Ema(_Ind):
    def __init__(self, period):
        super().__init__(period)
        self.ready_after = period
        self.seed = []

    def Update(self, _time, value):
        value = float(value)
        self.n += 1
        if self.n < self.period:
            self.seed.append(value)
        elif self.n == self.period:
            self.seed.append(value)
            self.Current.Value = sum(self.seed) / self.period
        else:
            k = 2.0 / (self.period + 1)
            self.Current.Value = value * k + self.Current.Value * (1 - k)


class _Rsi(_Ind):
    def __init__(self, period):
        super().__init__(period)
        self.ready_after = period + 1
        self.prev = None
        self.gains, self.losses = [], []
        self.g = self.l = 0.0

    def Update(self, _time, value):
        value = float(value)
        self.n += 1
        if self.prev is not None:
            d = value - self.prev
            gain, loss = max(d, 0.0), max(-d, 0.0)
            if len(self.gains) < self.period:
                self.gains.append(gain)
                self.losses.append(loss)
                if len(self.gains) == self.period:
                    self.g, self.l = sum(self.gains) / self.period, sum(self.losses) / self.period
            else:
                self.g = (self.g * (self.period - 1) + gain) / self.period
                self.l = (self.l * (self.period - 1) + loss) / self.period
            if len(self.gains) == self.period:
                self.Current.Value = 100.0 - 100.0 / (1.0 + self.g / self.l)
        self.prev = value


class _Obv(_Ind):
    def __init__(self):
        super().__init__(1)
        self.prev = None
        self.total = 0.0

    def Update(self, bar):
        close, volume = float(bar.Close), float(bar.Volume)
        if self.prev is not None:
            self.total += volume if close > self.prev else -volume if close < self.prev else 0.0
        self.prev = close
        self.n += 1
        self.Current.Value = self.total


class _Bb(_Ind):
    def __init__(self, period, k):
        super().__init__(period)
        self.ready_after, self.k, self.w = period, k, []
        self.Price = _Value()
        self.MiddleBand, self.UpperBand, self.LowerBand = _Value(), _Value(), _Value()

    def Update(self, _time, value):
        value = float(value)
        self.n += 1
        self.Price.Current.Value = value
        self.w = (self.w + [value])[-self.period:]
        if len(self.w) == self.period:
            mean = sum(self.w) / self.period
            sd = math.sqrt(sum((x - mean) ** 2 for x in self.w) / self.period)
            self.MiddleBand.Current.Value, self.UpperBand.Current.Value = mean, mean + self.k * sd
            self.LowerBand.Current.Value = mean - self.k * sd


def _run(indicators: str, entry: str, outputs: dict, fakes: dict, interval_bars=None):
    code = _generate(_doc(indicators, entry))
    lines = code.split("\n")
    start = next(i for i, line in enumerate(lines) if "# TradeBar 생성" in line or "# Decimal-only 지표 업데이트" in line or "# source 입력 지표 업데이트" in line)
    stop = next(i for i, line in enumerate(lines) if "워밍업 프리롤 구간" in line)
    block = textwrap.dedent("\n".join(lines[start:stop]))
    indicators_by_alias = {alias: factory() for alias, factory in fakes.items()}
    owner = SimpleNamespace(indicators={"005930": indicators_by_alias})
    results = {}
    for i, row in enumerate(interval_bars or _bars()):
        bar = SimpleNamespace(Time=i, Open=row["open"], High=row["high"], Low=row["low"],
                              Close=row["close"], Volume=row["volume"])
        trade_bar = SimpleNamespace()
        scope = {"self": owner, "symbol": "005930", "bar": bar, "price": bar.Close, "math": math,
                 "Decimal": Decimal, "TradeBar": lambda: trade_bar}
        exec(block, scope)
        for label, (alias, output) in outputs.items():
            expression = _read_expression(alias, output)
            results.setdefault(label, []).append(
                eval(expression.replace("{name}", f"self.indicators['005930']['{alias}']"), scope)
                if indicators_by_alias[alias].IsReady else float("nan"))
    return results


def _read_expression(alias, output):
    ind_id = _ID_BY_ALIAS[alias]
    info = INDICATOR_REGISTRY[ind_id]
    if info.outputs and output in info.outputs:
        return info.outputs[output]
    return info.value_template or "{name}.Current.Value"


_ID_BY_ALIAS = {"rsi14": "rsi", "e": "ema", "s": "sma", "obv1": "obv", "bb": "bollinger", "s5": "sma", "e5": "ema"}

# Rust engine values for the same 40 bars (cargo test ... source_chain_tests::sb_golden --nocapture).
RUST_GOLDEN = {
    "SMA(RSI14,9)[22]": 68.750200208152, "SMA(RSI14,9)[39]": 67.224490049586,
    "EMA(RSI14,9)[22]": 68.750200208152, "EMA(RSI14,9)[39]": 67.708233782323,
    "EMA(OBV,10)[39]": 52223.653658318588, "EMA(hlc3,10)[39]": 119.264834939798,
    "SMA(volume,10)[39]": 2500.0, "BB(RSI14,10,2)upper[39]": 72.546423315484,
    "BB(RSI14,10,2)percent_b[39]": 0.831214165329, "EMA(SMA(RSI14,5),5)[39]": 66.753130324337,
}
RSI = "    - {id: rsi, alias: rsi14, params: {period: 14}}\n"


def _close(label, got):
    want = RUST_GOLDEN[label]
    assert abs(got - want) <= 1e-9 * max(1.0, abs(want)) or abs(got - want) <= 1e-9, f"{label}: LEAN-sim {got} != Rust {want}"


def test_golden_sma_and_ema_of_rsi_match_rust():
    r = _run(RSI + "    - {id: sma, alias: s, params: {period: 9, source: rsi14}}\n", "s",
             {"s": ("s", "value")}, {"rsi14": lambda: _Rsi(14), "s": lambda: _Sma(9)})
    assert all(math.isnan(v) for v in r["s"][:22]) and math.isfinite(r["s"][22])
    _close("SMA(RSI14,9)[22]", r["s"][22]); _close("SMA(RSI14,9)[39]", r["s"][39])
    r = _run(RSI + "    - {id: ema, alias: e, params: {period: 9, source: rsi14}}\n", "e",
             {"e": ("e", "value")}, {"rsi14": lambda: _Rsi(14), "e": lambda: _Ema(9)})
    assert all(math.isnan(v) for v in r["e"][:22])
    _close("EMA(RSI14,9)[22]", r["e"][22]); _close("EMA(RSI14,9)[39]", r["e"][39])


def test_golden_obv_hlc3_volume_chains_match_rust():
    r = _run("    - {id: obv, alias: obv1}\n    - {id: ema, alias: e, params: {period: 10, source: obv1}}\n", "e",
             {"e": ("e", "value")}, {"obv1": _Obv, "e": lambda: _Ema(10)})
    _close("EMA(OBV,10)[39]", r["e"][39])
    r = _run("    - {id: ema, alias: e, params: {period: 10, source: hlc3}}\n", "e",
             {"e": ("e", "value")}, {"e": lambda: _Ema(10)})
    _close("EMA(hlc3,10)[39]", r["e"][39])
    r = _run("    - {id: sma, alias: s, params: {period: 10, source: volume}}\n", "s",
             {"s": ("s", "value")}, {"s": lambda: _Sma(10)})
    _close("SMA(volume,10)[39]", r["s"][39])


def test_golden_bollinger_and_three_level_chain_match_rust():
    text = RSI + "    - {id: bollinger, alias: bb, output: upper, params: {period: 10, std: 2.0, source: rsi14}}\n"
    r = _run(text, "bb", {"upper": ("bb", "upper"), "pb": ("bb", "percent_b")},
             {"rsi14": lambda: _Rsi(14), "bb": lambda: _Bb(10, 2.0)})
    _close("BB(RSI14,10,2)upper[39]", r["upper"][39]); _close("BB(RSI14,10,2)percent_b[39]", r["pb"][39])
    text = (RSI + "    - {id: sma, alias: s5, params: {period: 5, source: rsi14}}\n"
            "    - {id: ema, alias: e5, params: {period: 5, source: s5}}\n")
    r = _run(text, "e5", {"e5": ("e5", "value")},
             {"rsi14": lambda: _Rsi(14), "s5": lambda: _Sma(5), "e5": lambda: _Ema(5)})
    _close("EMA(SMA(RSI14,5),5)[39]", r["e5"][39])


# ---- 교차 주기·벤치마크 부모 (WTS 2ca5d9e8 와 같은 규칙) -----------------------------------

def _scoped(indicators: str, conditions: str) -> str:
    return (f'version: "1.1"\nmetadata: {{name: sb}}\nstrategy:\n  id: sb\n  indicators:\n{indicators}'
            f"  entry:\n    logic: AND\n    conditions:\n{conditions}"
            "  exit:\n    logic: OR\n    conditions:\n      - {indicator: rsi_ma, operator: less_than, value: -1000000, series_timeframe: 1d}\n")


def test_parent_without_explicit_series_inherits_child_series():
    text = _scoped("    - {id: rsi, alias: rsi14, params: {period: 14}}\n"
                   "    - {id: sma, alias: rsi_ma, params: {period: 9, source: rsi14}}\n",
                   "      - {indicator: rsi_ma, operator: greater_than, value: 0, series_timeframe: 1d}\n")
    schema = StrategyFileLoader.load_schema_with_params(text, {})
    generator = LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="15m", currency="KRW"))
    assert generator._alias_series["rsi14"] == generator._alias_series["rsi_ma"] is not None
    generator.generate(["005930"], "2026-01-01", "2026-03-31")


def test_explicit_series_mismatch_and_benchmark_parent_are_rejected():
    mismatch = _scoped("    - {id: rsi, alias: rsi14, params: {period: 14}}\n"
                       "    - {id: sma, alias: rsi_ma, params: {period: 9, source: rsi14}}\n",
                       "      - {indicator: rsi_ma, operator: greater_than, value: 0, series_timeframe: 1d}\n"
                       "      - {indicator: rsi14, operator: greater_than, value: 0}\n"
                       "      - {indicator: rsi14, operator: greater_than, value: 0, series_timeframe: 1w}\n")
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_INVALID|다른 계열"):
        _generate(mismatch)
    beta = _scoped("    - {id: beta, alias: b, params: {period: 20}}\n"
                   "    - {id: sma, alias: rsi_ma, params: {period: 9, source: b}}\n",
                   "      - {indicator: rsi_ma, operator: greater_than, value: 0, series_timeframe: 1d}\n")
    with pytest.raises(ValueError, match="INDICATOR_SOURCE_INVALID.*beta"):
        _generate(beta)
