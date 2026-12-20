"""Behavioral regression tests for the BT LEAN P1 audit fixes (P1-02/06/08/09/19/20)."""
from __future__ import annotations

import ast
import math
import textwrap
from datetime import UTC, datetime
from decimal import Decimal
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest
import yaml
from lean_catalog_support import ui_indicator_params, ui_indicators
from kis_backtest.codegen.execution import execution_fill_price
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.core.risk_policy import resolve_policy, validate_policy
from kis_backtest.file.loader import StrategyFileLoader

UI_DEFAULTS = {definition["id"]: ui_indicator_params(definition) for definition in ui_indicators()}


def _schema(document: dict):
    return StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})


def _generate(document: dict, *, market: str = "krx", interval: str = "1d", **config_kwargs):
    code_cfg = CodeGenConfig(
        market=market,
        interval=interval,
        currency="USD" if market == "us" else "KRW",
        symbol_markets={"005930": "KOSPI"} if market == "krx" else None,
        **config_kwargs,
    )
    generator = LeanCodeGenerator(_schema(document), code_cfg)
    code = generator.generate(["005930" if market == "krx" else "AAPL"], "2026-01-01", "2026-03-31")
    return generator, code


def _indicator_document(
    indicator_id: str,
    params: dict,
    output: str = "value",
    *,
    alias: str = "ind_1",
    extra_conditions: list | None = None,
    timeframe: str | None = None,
    candlesticks: list | None = None,
    risk: dict | None = None,
    position_sizing: dict | None = None,
) -> dict:
    condition = {
        "indicator": alias,
        "indicator_output": output,
        "operator": "greater_than",
        "value": -1e12,
    }
    exit_condition = {
        "indicator": alias,
        "indicator_output": output,
        "operator": "less_than",
        "value": 1e12,
    }
    if timeframe is not None:
        condition["series_target"] = "self"
        condition["series_timeframe"] = timeframe
        exit_condition["series_target"] = "self"
        exit_condition["series_timeframe"] = timeframe
    conditions = [condition] + list(extra_conditions or [])
    strategy = {
        "id": f"p1_{indicator_id}",
        "indicators": [{"id": indicator_id, "alias": alias, "output": output, "params": params}],
        "entry": {"logic": "AND", "conditions": conditions},
        "exit": {"logic": "OR", "conditions": [exit_condition]},
    }
    if candlesticks is not None:
        strategy["candlesticks"] = candlesticks
    if position_sizing is not None:
        strategy["position_sizing"] = position_sizing
    document = {
        "version": "1.2",
        "metadata": {"name": f"p1 {indicator_id}"},
        "strategy": strategy,
    }
    if risk is not None:
        document["risk"] = risk
    return document


def _update_block(code: str) -> str:
    lines = code.split("\n")
    start = next(
        i for i, line in enumerate(lines)
        if "# TradeBar 생성" in line or "# Decimal-only 지표 업데이트" in line
        or "# source 입력 지표 업데이트 (지표 위 지표)" in line
    )
    stop = next(i for i, line in enumerate(lines) if "워밍업 프리롤 구간" in line)
    return textwrap.dedent("\n".join(lines[start:stop]))


def _between_comments(code: str, start_marker: str, stop_marker: str) -> str:
    lines = code.split("\n")
    start = next(i for i, line in enumerate(lines) if start_marker in line) + 1
    stop = next(i for i, line in enumerate(lines) if stop_marker in line)
    return textwrap.dedent("\n".join(lines[start:stop]))


class _RollingExtreme:
    def __init__(self, period, kind):
        self.period = period
        self.kind = kind
        self.values = []
        self.Current = SimpleNamespace(Value=float("nan"))

    @property
    def IsReady(self):
        return len(self.values) >= self.period

    def Update(self, _time, value):
        self.values = (self.values + [float(value)])[-self.period:]
        if len(self.values) == self.period:
            self.Current.Value = max(self.values) if self.kind == "max" else min(self.values)


# ── P1-02: maximum/minimum `source` validation + LEAN codegen ───────────────────

def test_p1_02_validator_accepts_only_supported_source_values():
    assert IndicatorValidator.validate("maximum", {"period": 20}).is_valid
    assert IndicatorValidator.validate("maximum", {"period": 20, "source": "close"}).is_valid
    assert IndicatorValidator.validate("maximum", {"period": 20, "source": "high"}).is_valid
    assert IndicatorValidator.validate("minimum", {"period": 20, "source": "close"}).is_valid
    assert IndicatorValidator.validate("minimum", {"period": 20, "source": "low"}).is_valid
    assert IndicatorValidator.resolve_params("maximum", {"period": 20})["source"] == "close"
    assert IndicatorValidator.resolve_params("minimum", {"period": 20})["source"] == "close"

    for indicator_id, source in [
        ("maximum", "low"),
        ("maximum", "hlc3"),
        ("maximum", ""),
        ("maximum", None),
        ("maximum", 5),
        ("minimum", "high"),
        ("minimum", "hlc3"),
        ("minimum", ""),
        ("minimum", None),
        ("minimum", 5),
    ]:
        result = IndicatorValidator.validate(indicator_id, {"period": 20, "source": source})
        assert not result.is_valid, (indicator_id, source)
        assert any("source" in error.param_name or "source" in error.message for error in result.errors)


@pytest.mark.parametrize(
    "indicator_id,source,selector",
    [
        ("maximum", "close", lambda b: float(b.Close)),
        ("maximum", "high", lambda b: float(b.High)),
        ("minimum", "close", lambda b: float(b.Close)),
        ("minimum", "low", lambda b: float(b.Low)),
    ],
)
def test_p1_02_generated_source_update_uses_selected_price_field(indicator_id, source, selector):
    generator, code = _generate(
        _indicator_document(indicator_id, {"period": 20, "source": source}, "value", alias="x")
    )
    init_code, _ = generator._generate_indicator_init()
    kind = "max" if indicator_id == "maximum" else "min"
    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {
        "self": stub, "symbol": "005930",
        "Maximum": lambda period: _RollingExtreme(period, "max"),
        "Minimum": lambda period: _RollingExtreme(period, "min"),
    })
    update = _update_block(code)
    if source in ("high", "low"):
        expected_field = "High" if source == "high" else "Low"
        assert f"float(bar.{expected_field})" in update
    bars = []
    for index in range(25):
        close = 100.0 + index
        bar = SimpleNamespace(
            Time=index,
            Open=close - 1.0,
            High=close + 5.0 + (index % 3),
            Low=close - 7.0 - (index % 4),
            Close=close,
            Volume=1000.0 + index,
        )
        bars.append(bar)
        exec(update, {
            "self": stub, "symbol": "005930", "bar": bar, "price": bar.Close,
            "math": math, "Decimal": Decimal, "TradeBar": lambda: SimpleNamespace(),
        })
        got = stub.indicators["005930"]["x"].Current.Value
        if index < 19:
            assert math.isnan(got)
        else:
            expected = (max if kind == "max" else min)(selector(item) for item in bars[-20:])
            assert abs(got - expected) <= 1e-9, (index, indicator_id, source, got, expected)


@pytest.mark.parametrize("indicator_id,source,field", [
    ("maximum", "high", "High"),
    ("minimum", "low", "Low"),
])
def test_p1_02_aux_series_source_high_low_updates_from_auxiliary_bar(indicator_id, source, field):
    document = _indicator_document(
        indicator_id, {"period": 20, "source": source}, "value", alias="x", timeframe="1d"
    )
    _, code = _generate(document, interval="15m")
    block = code[code.index("self.indicators[symbol]['x'].Update"):]
    assert f"float(sbar.{field})" in block
    compile(code, "<lean:aux-max-min>", "exec")


# ── P1-06: price_source / ma_gap_pct / high_breakout_level ─────────────────────

def _exec_custom_updates(generator, stub, bars, *, series_key=None, replace=None):
    for bar in bars:
        code = generator._generate_indicator_values(series_key, updates_only=True)
        scope = {
            "self": stub, "symbol": "005930", "bar": bar, "price": bar.Close,
            "math": math,
        }
        if replace:
            code = code.replace(*replace)
        exec(textwrap.dedent(code), scope)


def _rust_ma_gap(values, fast_period, slow_period, lookback):
    def sma_series(period):
        out = [float("nan")] * len(values)
        for i in range(period - 1, len(values)):
            out[i] = sum(values[i + 1 - period:i + 1]) / period
        return out

    fast = sma_series(fast_period)
    slow = sma_series(slow_period)
    gaps = []
    for f, s in zip(fast, slow):
        if math.isnan(f) or math.isnan(s) or s == 0:
            gaps.append(float("nan"))
        else:
            gaps.append((abs(f - s) / abs(s)) * 100.0)
    changes = [float("nan")] * len(values)
    for i in range(lookback, len(values)):
        if not math.isnan(gaps[i]) and not math.isnan(gaps[i - lookback]):
            changes[i] = gaps[i] - gaps[i - lookback]
    return gaps, changes


def test_p1_06_price_source_emits_all_rust_fields():
    generator, _ = _generate(_indicator_document("price_source", {}, "close", alias="px"))
    init_code, _ = generator._generate_indicator_init()
    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {"self": stub, "symbol": "005930"})
    bars = [
        SimpleNamespace(Time=0, Open=100.0, High=111.0, Low=95.0, Close=105.0, Volume=1234.0),
        SimpleNamespace(Time=1, Open=110.0, High=112.0, Low=99.0, Close=103.0, Volume=50.0),
    ]
    _exec_custom_updates(generator, stub, bars)
    assert stub.indicators["005930"]["px"] == {
        "close": 103.0, "open": 110.0, "high": 112.0, "low": 99.0,
        "volume": 50.0, "change": -7.0,
    }
    assert generator._indicator_value_expr("px", "value") == "self.indicators[symbol]['px'].get('close', float('nan'))"
    assert generator._indicator_value_expr("px", "close") == "self.indicators[symbol]['px'].get('close', float('nan'))"
    assert generator._indicator_value_expr("px", "price") == "self.indicators[symbol]['px'].get('close', float('nan'))"
    assert generator._indicator_value_expr("px", "change") == "self.indicators[symbol]['px'].get('change', float('nan'))"


def test_p1_06_ma_gap_pct_primary_matches_rust_formula():
    params = {"fast_period": 5, "slow_period": 10, "lookback_bars": 3}
    generator, _ = _generate(_indicator_document("ma_gap_pct", params, "gap_pct", alias="gap"))
    init_code, _ = generator._generate_indicator_init()
    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {"self": stub, "symbol": "005930"})
    closes = [100.0 + i * 0.7 + ((i % 4) - 1.5) * 1.1 for i in range(20)]
    bars = [
        SimpleNamespace(Time=i, Open=c, High=c + 1, Low=c - 1, Close=c, Volume=100.0)
        for i, c in enumerate(closes)
    ]
    expected_gaps, expected_changes = _rust_ma_gap(closes, 5, 10, 3)
    for i, bar in enumerate(bars):
        _exec_custom_updates(generator, stub, [bar])
        stored = stub.indicators["005930"]["gap"]
        for key, expected in (("gap_pct", expected_gaps), ("change_pct", expected_changes)):
            got, want = stored[key], expected[i]
            if math.isnan(want):
                assert math.isnan(got), (i, key, got)
            else:
                assert abs(got - want) <= 1e-9 * max(1.0, abs(want)), (i, key, got, want)


def test_p1_06_ma_gap_pct_aux_series_matches_rust_formula():
    params = {"fast_period": 3, "slow_period": 5, "lookback_bars": 2}
    document = _indicator_document("ma_gap_pct", params, "gap_pct", alias="gap", timeframe="1d")
    generator, code = _generate(document, interval="15m")
    compile(code, "<lean:aux-ma-gap>", "exec")
    key = generator._series_key("self", "1d")
    stub = SimpleNamespace(
        symbols=["005930"], indicators={"005930": {}}, prev_values={"005930": {}},
        series_symbols={"005930": {key: "aux"}}, series_px={"005930": {}},
        value_history={"005930": {}},
    )
    init_code, _ = generator._generate_indicator_init()
    exec(textwrap.dedent(init_code), {"self": stub, "symbol": "005930", "math": math})
    series_code = textwrap.dedent(generator._generate_series_blocks())
    closes = [100.0 + i * 1.3 for i in range(9)]
    expected_gaps, expected_changes = _rust_ma_gap(closes, 3, 5, 2)

    class Data(dict):
        def ContainsKey(self, symbol):
            return symbol in self

    for i, close in enumerate(closes):
        sbar = SimpleNamespace(Time=i, Open=close - 1, High=close + 1, Low=close - 2,
                               Close=close, Volume=10.0)
        exec(series_code, {
            "self": stub, "symbol": "005930", "math": math,
            "data": Data({"aux": sbar}),
        })
        stored = stub.indicators["005930"]["gap"]
        for k, expected in (("gap_pct", expected_gaps), ("change_pct", expected_changes)):
            got, want = stored[k], expected[i]
            if math.isnan(want):
                assert math.isnan(got), (i, k, got)
            else:
                assert abs(got - want) <= 1e-9 * max(1.0, abs(want)), (i, k, got, want)


def test_p1_06_high_breakout_level_matches_rust_formula():
    params = {"lookback_bars": 4, "offset_bars": 2, "breakout_pct": 1.5}
    generator, _ = _generate(
        _indicator_document("high_breakout_level", params, "value", alias="bo")
    )
    init_code, _ = generator._generate_indicator_init()
    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {"self": stub, "symbol": "005930"})
    highs = [10.0 + i + (i % 3) * 2.0 for i in range(12)]
    bars = [
        SimpleNamespace(Time=i, Open=h - 1, High=h, Low=h - 3, Close=h - 0.5, Volume=1.0)
        for i, h in enumerate(highs)
    ]
    for i, bar in enumerate(bars):
        _exec_custom_updates(generator, stub, [bar])
        got = stub.indicators["005930"]["bo"]
        window = 4 + 2
        if i + 1 < window:
            assert math.isnan(got), (i, got)
        else:
            ref = max(highs[i + 1 - window:i + 1 - 2])
            assert abs(got - ref * 1.015) <= 1e-9, (i, got, ref * 1.015)


@pytest.mark.parametrize("indicator_id,params,output", [
    ("ma_gap_pct", {"fast_period": 60, "slow_period": 120, "lookback_bars": 5}, "gap_pct"),
    ("price_source", {}, "close"),
    ("high_breakout_level", {"lookback_bars": 20, "offset_bars": 1, "breakout_pct": 1.0}, "value"),
    ("maximum", {"period": 20, "source": "high"}, "value"),
    ("minimum", {"period": 20, "source": "low"}, "value"),
])
def test_p1_06_and_p1_02_new_indicators_compile_on_aux_series(indicator_id, params, output):
    document = _indicator_document(
        indicator_id, params, output, alias="aux_ind", timeframe="1d"
    )
    generator, code = _generate(document, interval="15m")
    assert generator._alias_series["aux_ind"] is not None
    compile(code, f"<lean:aux:{indicator_id}>", "exec")


def test_p1_06_builtin_template_ma_gap_pct_aux_validates_and_generates():
    template = (
        Path(__file__).resolve().parents[1]
        / "templates/kospi_daily_breakout_15m_scale_in.kis.yaml"
    )
    schema = StrategyFileLoader.load_schema_with_params(template.read_text(encoding="utf-8"), {})
    code = LeanCodeGenerator(
        schema, CodeGenConfig(market="krx", interval="15m", currency="KRW")
    ).generate(["005930"], "2026-01-01", "2026-06-30")
    compile(code, "<lean:kospi-scale-in>", "exec")
    assert "self.indicators[symbol]['stock_day_gap_60_120__closes']" in code
    assert "ma_gap_closes.append(float(sbar.Close))" in code


def test_p1_06_lean_boundary_does_not_block_the_three_indicators():
    from lean_backend.strategy_support import collect_lean_unsupported_strategy_features

    text = yaml.safe_dump(
        _indicator_document("ma_gap_pct", UI_DEFAULTS["ma_gap_pct"], "gap_pct", alias="gap")
    )
    assert collect_lean_unsupported_strategy_features(text, {}) == []
    for indicator_id, default_output in (
        ("price_source", "close"),
        ("high_breakout_level", "value"),
    ):
        text = yaml.safe_dump(
            _indicator_document(indicator_id, UI_DEFAULTS[indicator_id], default_output, alias="x")
        )
        assert collect_lean_unsupported_strategy_features(text, {}) == []


# ── P1-08: dict parent extraction + zero-lag ordering ──────────────────────────

DICT_SOURCE_CASES = [
    ("opening_range", "high"),
    ("time_window_guard", "allow_entry"),
    ("rsi_regime", "bull"),
    ("macd_divergence", "bull"),
    ("rsi_divergence", "bull"),
    ("stochastic_divergence", "bull"),
    ("adaptive_exit", "trail_level"),
    ("supercycle_regime", "active"),
    ("higher_tf_rsi_regime", "bull"),
    ("recent_extrema_band", "high_trigger"),
    ("ma_gap_pct", "gap_pct"),
    ("price_source", "close"),
    ("foreign_net_buy", "value"),
    ("inst_net_buy", "value"),
    ("retail_net_buy", "value"),
]


class _RecordingIndicator:
    def __init__(self, period=1):
        self.period = period
        self.received = []
        self.Current = SimpleNamespace(Value=float("nan"))

    @property
    def IsReady(self):
        return True

    def Update(self, _time, value):
        value = float(value)
        self.received.append(value)
        self.Current.Value = value


@pytest.mark.parametrize("indicator_id,default_key", DICT_SOURCE_CASES)
def test_p1_08_dict_custom_parent_source_chaining_extracts_output_key(indicator_id, default_key):
    document = {
        "version": "1.2",
        "metadata": {"name": f"chain {indicator_id}"},
        "strategy": {
            "id": f"chain_{indicator_id}",
            "indicators": [
                {"id": indicator_id, "alias": "p", "params": UI_DEFAULTS[indicator_id]},
                {"id": "sma", "alias": "c", "params": {"period": 2, "source": "p"}},
            ],
            "entry": {"logic": "AND", "conditions": [
                {"indicator": "c", "operator": "greater_than", "value": -1e12}
            ]},
            "exit": {"logic": "OR", "conditions": [
                {"indicator": "c", "operator": "less_than", "value": 1e12}
            ]},
        },
    }
    generator, code = _generate(document)
    compile(code, f"<lean:chain:{indicator_id}>", "exec")
    expected_expr = f"self.indicators[symbol]['p'].get('{default_key}', float('nan'))"
    assert generator._indicator_value_expr("p", "value") == expected_expr
    source_lines = generator._generate_source_update_lines(None, "bar", " " * 12, late=True)
    text = "\n".join(source_lines)
    assert f"float({expected_expr})" in text
    assert "float(self.indicators[symbol]['p'])" not in text

    child = _RecordingIndicator(2)
    stub = SimpleNamespace(indicators={"005930": {"p": {default_key: 7.5}, "c": child}})
    scope = {
        "self": stub, "symbol": "005930",
        "bar": SimpleNamespace(Time=0, Open=1, High=2, Low=0.5, Close=1.5, Volume=1.0),
        "math": math, "Decimal": Decimal,
    }
    exec(textwrap.dedent(text), scope)
    assert child.received == [7.5]


def _chain_document(indicators, entry_alias, *, timeframe=None):
    entry_cond = {"indicator": entry_alias, "operator": "greater_than", "value": -1e12}
    exit_cond = {"indicator": entry_alias, "operator": "less_than", "value": 1e12}
    if timeframe:
        for cond in (entry_cond, exit_cond):
            cond.update(series_target="self", series_timeframe=timeframe)
    return {
        "version": "1.2",
        "metadata": {"name": "chain"},
        "strategy": {
            "id": "chain",
            "indicators": indicators,
            "entry": {"logic": "AND", "conditions": [entry_cond]},
            "exit": {"logic": "OR", "conditions": [exit_cond]},
        },
    }


def test_p1_08_custom_parent_multihop_chain_has_no_one_bar_lag():
    document = _chain_document(
        [
            {"id": "price_source", "alias": "px", "output": "close"},
            {"id": "ema", "alias": "e", "params": {"period": 3, "source": "px"}},
            {"id": "sma", "alias": "g", "params": {"period": 2, "source": "e"}},
        ],
        "g",
    )
    generator, code = _generate(document)
    init_code, _ = generator._generate_indicator_init()
    created = {}

    def _ema(period):
        created["e"] = _RecordingIndicator(period)
        return created["e"]

    def _sma(period):
        created["g"] = _RecordingIndicator(period)
        return created["g"]

    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {
        "self": stub, "symbol": "005930",
        "ExponentialMovingAverage": _ema, "SimpleMovingAverage": _sma,
    })
    block = _between_comments(
        code,
        "# Manually driven custom helpers must consume this bar before readiness.",
        "# 지표 준비 확인",
    )
    closes = [10.0, 20.0, 30.0, 40.0, 50.0]
    for index, close in enumerate(closes):
        bar = SimpleNamespace(Time=index, Open=close - 1, High=close + 1, Low=close - 2,
                              Close=close, Volume=5.0)
        exec(block, {
            "self": stub, "symbol": "005930", "bar": bar, "price": bar.Close,
            "math": math, "Decimal": Decimal,
        })
        assert created["e"].received[-1] == close
        assert created["g"].received[-1] == close


def test_p1_08_supertrend_direction_parent_has_no_one_bar_lag():
    document = _chain_document(
        [
            {"id": "supertrend", "alias": "st", "output": "direction",
             "params": {"period": 10, "multiplier": 3.0}},
            {"id": "ema", "alias": "e", "params": {"period": 3, "source": "st"}},
            {"id": "sma", "alias": "g", "params": {"period": 2, "source": "e"}},
        ],
        "e",
    )
    generator, code = _generate(document)
    init_code, _ = generator._generate_indicator_init()
    created = {}
    st_instance = SimpleNamespace(IsReady=True, Current=SimpleNamespace(Value=float("nan")))

    def _ema(period):
        created["e"] = _RecordingIndicator(period)
        return created["e"]

    def _sma(period):
        created["g"] = _RecordingIndicator(period)
        return created["g"]

    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {
        "self": stub, "symbol": "005930",
        "SuperTrend": lambda *args: st_instance,
        "MovingAverageType": SimpleNamespace(Wilders="Wilders"),
        "ExponentialMovingAverage": _ema, "SimpleMovingAverage": _sma,
    })
    assert stub.indicators["005930"]["st"] is st_instance
    block = _between_comments(
        code,
        "# Manually driven custom helpers must consume this bar before readiness.",
        "# 지표 준비 확인",
    )
    cases = [(100.0, 90.0, 1.0), (100.0, 110.0, -1.0)]
    for index, (close, st_value, expected_dir) in enumerate(cases):
        st_instance.Current.Value = st_value
        bar = SimpleNamespace(Time=index, Open=close, High=close + 1, Low=close - 1,
                              Close=close, Volume=1.0)
        exec(block, {
            "self": stub, "symbol": "005930", "bar": bar, "price": bar.Close,
            "math": math, "Decimal": Decimal,
        })
        assert created["e"].received[-1] == expected_dir
        assert created["g"].received[-1] == expected_dir


def test_p1_08_aux_series_custom_parent_source_child_has_no_one_bar_lag():
    document = _chain_document(
        [
            {"id": "price_source", "alias": "px", "output": "close"},
            {"id": "sma", "alias": "s", "params": {"period": 2, "source": "px"}},
        ],
        "s",
        timeframe="1d",
    )
    generator, code = _generate(document, interval="15m")
    key = generator._series_key("self", "1d")
    init_code, _ = generator._generate_indicator_init()
    child = _RecordingIndicator(2)
    stub = SimpleNamespace(
        symbols=["005930"], indicators={"005930": {}}, prev_values={"005930": {}},
        series_symbols={"005930": {key: "aux"}}, series_px={"005930": {}},
        value_history={"005930": {}},
    )
    exec(textwrap.dedent(init_code), {
        "self": stub, "symbol": "005930", "math": math,
        "SimpleMovingAverage": lambda period: child,
    })
    series_code = textwrap.dedent(generator._generate_series_blocks())

    class Data(dict):
        def ContainsKey(self, symbol):
            return symbol in self

    for index, close in enumerate([11.0, 22.0, 33.0]):
        sbar = SimpleNamespace(Time=index, Open=close - 1, High=close + 1, Low=close - 2,
                               Close=close, Volume=1.0)
        exec(series_code, {
            "self": stub, "symbol": "005930", "math": math, "data": Data({"aux": sbar}),
            "Decimal": Decimal,
        })
        assert child.received[-1] == close


# ── P1-09: investor flow indicators direct LEAN codegen stays valid ────────────

@pytest.mark.parametrize("indicator_id", ["foreign_net_buy", "inst_net_buy", "retail_net_buy"])
@pytest.mark.parametrize("output", ["value", "qty", "consecutive_days"])
def test_p1_09_investor_flow_direct_codegen_is_valid_python_and_masked_nan(indicator_id, output):
    from kis_backtest.core.indicator import INDICATOR_REGISTRY

    document = _indicator_document(indicator_id, {"period": 1}, output, alias="flow")
    generator, code = _generate(document)
    compile(code, f"<lean:{indicator_id}:{output}>", "exec")
    assert "']_qty" not in code and "']_consecutive" not in code
    assert "']_qty" not in generator._generate_indicator_init()[0]
    assert f"self.indicators[symbol]['flow'].Update" not in code
    # Registry output templates themselves must expand into valid Python expressions.
    tmpl = INDICATOR_REGISTRY[indicator_id].outputs[output]
    compile(tmpl.replace("{name}", "self.indicators[symbol]['flow']"), f"<tmpl:{indicator_id}:{output}>", "eval")
    # Investor flow indicators must never enter LEAN .Update() loops.
    assert generator._get_tradebar_indicator_aliases() == ([], [])

    init_code, _ = generator._generate_indicator_init()
    stub = SimpleNamespace(indicators={"005930": {}}, prev_values={"005930": {}})
    exec(textwrap.dedent(init_code), {"self": stub, "symbol": "005930"})
    stored = stub.indicators["005930"]["flow"]
    assert set(stored) == {"value", "qty", "consecutive_days"}
    bars = [SimpleNamespace(Time=i, Open=100.0, High=101.0, Low=99.0, Close=100.0, Volume=10.0)
            for i in range(3)]
    # Execute the actual generated indicator-update section from OnData (must not call .Update() on dict/float).
    ondata_update = _between_comments(code, "# 지표 업데이트", "# 워밍업 프리롤 구간")
    for bar in bars:
        exec(ondata_update, {
            "self": stub, "symbol": "005930", "bar": bar, "price": bar.Close,
            "math": math, "Decimal": Decimal, "TradeBar": lambda: SimpleNamespace(),
        })
    _exec_custom_updates(generator, stub, bars)
    assert set(stub.indicators["005930"]["flow"]) == {"value", "qty", "consecutive_days"}
    assert all(math.isnan(v) for v in stub.indicators["005930"]["flow"].values())

    readout = textwrap.dedent(generator._generate_indicator_values(include_updates=False))
    scope = {"self": stub, "symbol": "005930", "math": math}
    exec(readout, scope)
    var_name = "flow" if output == "value" else f"flow_{output}"
    assert var_name in scope and math.isnan(scope[var_name])


def test_p1_09_investor_flow_resolve_params_defaults_period_to_one():
    for indicator_id in ("foreign_net_buy", "inst_net_buy", "retail_net_buy"):
        assert IndicatorValidator.resolve_params(indicator_id, {})["period"] == 1
        assert IndicatorValidator.validate(indicator_id, {}).is_valid


def test_p1_09_investor_flow_http_boundary_stays_blocked():
    from lean_backend.strategy_support import collect_lean_unsupported_strategy_features

    for indicator_id in ("foreign_net_buy", "inst_net_buy", "retail_net_buy"):
        text = yaml.safe_dump(_indicator_document(indicator_id, {"period": 1}, "value", alias="flow"))
        reasons = collect_lean_unsupported_strategy_features(text, {})
        assert any(reason.startswith("LEAN_INVESTOR_FLOW_UNSUPPORTED") for reason in reasons), reasons


# ── P1-19: force_exit_at_hhmm works with default allow_overnight=true ──────────

def _risk_document(risk: dict, *, watch_bot: dict | None = None) -> dict:
    document = {
        "version": "1.2",
        "metadata": {"name": "p1 time stop"},
        "strategy": {
            "id": "p1_time_stop",
            "indicators": [{"id": "sma", "alias": "ma", "params": {"period": 3}}],
            "entry": {"logic": "AND", "conditions": [
                {"indicator": "close", "operator": "greater_than", "compare_to": "ma"}
            ]},
            "exit": {"logic": "OR", "conditions": [
                {"indicator": "close", "operator": "less_than", "compare_to": "ma"}
            ]},
        },
        "risk": risk,
    }
    if watch_bot is not None:
        document["watch_bot"] = watch_bot
    return document


def test_p1_19_force_exit_triggers_with_default_allow_overnight_true():
    document = _risk_document({"time_stop": {"enabled": True, "force_exit_at_hhmm": "15:10"}})
    schema = _schema(document)
    assert schema.risk.policy["allow_overnight"] is True
    assert schema.risk.policy["force_exit"] == 15 * 60 + 10
    generator, code = _generate(document, interval="1m")
    algorithm = next(
        node for node in ast.parse(code).body
        if isinstance(node, ast.ClassDef) and node.name == "Algorithm"
    )
    method = next(
        node for node in algorithm.body
        if isinstance(node, ast.FunctionDef) and node.name == "_priority_exit_reason"
    )
    scope = {"math": math, "ZoneInfo": ZoneInfo}
    exec(compile(ast.Module(body=[method], type_ignores=[]), "<priority-exit>", "exec"), scope)
    reason = scope["_priority_exit_reason"]
    seoul = ZoneInfo("Asia/Seoul")
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 15, 9, tzinfo=seoul)) is None
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 15, 10, tzinfo=seoul)) == "FORCE_SELL"
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 15, 11, tzinfo=seoul)) == "FORCE_SELL"
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 6, 9, tzinfo=UTC)) is None
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 6, 10, tzinfo=UTC)) == "FORCE_SELL"


def test_p1_19_watch_bot_force_exit_also_triggers_with_default_allow_overnight():
    document = _risk_document(
        {},
        watch_bot={"time_window": {"force_exit_at_hhmm": "15:20"}},
    )
    schema = _schema(document)
    assert schema.risk.policy["allow_overnight"] is True
    assert schema.risk.policy["force_exit"] == 15 * 60 + 20
    _, code = _generate(document, interval="1m")
    algorithm = next(
        node for node in ast.parse(code).body
        if isinstance(node, ast.ClassDef) and node.name == "Algorithm"
    )
    method = next(
        node for node in algorithm.body
        if isinstance(node, ast.FunctionDef) and node.name == "_priority_exit_reason"
    )
    scope = {"math": math, "ZoneInfo": ZoneInfo}
    exec(compile(ast.Module(body=[method], type_ignores=[]), "<priority-exit>", "exec"), scope)
    reason = scope["_priority_exit_reason"]
    seoul = ZoneInfo("Asia/Seoul")
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 15, 19, tzinfo=seoul)) is None
    assert reason(None, 1, 100.0, datetime(2026, 7, 1, 15, 20, tzinfo=seoul)) == "FORCE_SELL"


def test_p1_19_force_exit_is_rejected_on_daily_bars_and_overnight_ban_still_needs_force_exit():
    policy = resolve_policy(
        {"risk": {"time_stop": {"enabled": True, "force_exit_at_hhmm": "15:10"}}}
    )
    validate_policy(policy, "1m")
    for interval in ("1d", "1w", "1mo", "1y"):
        with pytest.raises(ValueError, match="LEAN_RISK_POLICY_UNSUPPORTED.*intraday"):
            validate_policy(policy, interval)

    banned = resolve_policy({"watch_bot": {"time_window": {"allow_overnight": False}}})
    for interval in ("1m", "1d"):
        with pytest.raises(ValueError, match="force_exit_at_hhmm"):
            validate_policy(banned, interval)


# ── P1-20: removal of the KRW <1 floor in LEAN RiskPct sizing ──────────────────

class _Symbol(str):
    @property
    def Value(self):
        return str(self)


class _Portfolio:
    def __init__(self, cash, equity):
        self.Cash = cash
        self.TotalPortfolioValue = equity
        self.Quantity = 0


def _load_sizing_class(generator, code, *, math_module=math):
    algorithm = next(
        node for node in ast.parse(code).body
        if isinstance(node, ast.ClassDef) and node.name == "Algorithm"
    )
    methods = [
        node for node in algorithm.body
        if isinstance(node, ast.FunctionDef)
        and node.name in ("_entry_quantity", "_predict_fill", "_commission")
    ]
    scope = {
        "math": math_module,
        "execution_fill_price": execution_fill_price,
        "krx_tick_size": krx_tick_size,
    }
    module = ast.Module(body=[ast.ClassDef(name="Sizing", bases=[], keywords=[], body=methods, decorator_list=[])], type_ignores=[])
    exec(compile(ast.fix_missing_locations(module), "<generated sizing>", "exec"), scope)
    return scope["Sizing"]


def test_p1_20_us_stock_risk_pct_below_one_dollar_returns_exact_shares():
    document = _indicator_document(
        "sma", {"period": 3}, "value", alias="ma",
        risk={"stop_loss": {"enabled": True, "percent": 1.0}},
        position_sizing={"basis": "risk_pct", "value": 1},
    )
    generator, code = _generate(document, market="us", interval="1d", commission_rate=0.0, slippage=0.0)
    assert "risk_per_share < 1" not in code
    assert "if not math.isfinite(risk_per_share) or risk_per_share <= 0:" in code
    Sizing = _load_sizing_class(generator, code)
    stub = Sizing()
    stub.Portfolio = _Portfolio(cash=10_000.0, equity=10_000.0)
    stub.krx_instruments = {}
    stub.commission_rates = {}
    stub._last_bar_time = datetime(2026, 1, 2, 9, 30)
    symbol = _Symbol("AAPL")
    # $50 * 1.0% stop => $0.50 risk/share (< old $1 floor). $10,000 * 1% / $0.50 = 200.
    assert stub._entry_quantity(symbol, 50.0) == 200


def test_p1_20_zero_or_nonfinite_risk_per_share_returns_zero():
    document = _indicator_document(
        "sma", {"period": 3}, "value", alias="ma",
        risk={"stop_loss": {"enabled": True, "percent": 1.0}},
        position_sizing={"basis": "risk_pct", "value": 1},
    )
    generator, code = _generate(document, market="us", interval="1d", commission_rate=0.0, slippage=0.0)
    Sizing = _load_sizing_class(generator, code)
    stub = Sizing()
    stub.Portfolio = _Portfolio(cash=10_000.0, equity=10_000.0)
    stub.krx_instruments = {}
    stub.commission_rates = {}
    stub._last_bar_time = datetime(2026, 1, 2, 9, 30)
    symbol = _Symbol("AAPL")
    stub._predict_fill = lambda price, symbol: 0.0
    assert stub._entry_quantity(symbol, 50.0) == 0

    class NonFiniteMath:
        def __getattr__(self, name):
            return getattr(math, name)

        def isfinite(self, value):
            return False

    NonFiniteSizing = _load_sizing_class(generator, code, math_module=NonFiniteMath())
    nonfinite = NonFiniteSizing()
    nonfinite.Portfolio = _Portfolio(cash=10_000.0, equity=10_000.0)
    nonfinite.krx_instruments = {}
    nonfinite.commission_rates = {}
    nonfinite._last_bar_time = datetime(2026, 1, 2, 9, 30)
    assert nonfinite._entry_quantity(symbol, 50.0) == 0
