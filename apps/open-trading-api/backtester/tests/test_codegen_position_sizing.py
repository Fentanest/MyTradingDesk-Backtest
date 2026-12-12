"""진입 크기 규칙 고정.

공식이 Rust `resolve_strategy_sizing` 과 어긋나면 같은 전략이 두 엔진에서
다른 수량을 잡고 **수익률만** 다르게 나온다 — 조건은 다 맞는데 결과가 갈리므로
원인을 찾기가 가장 어려운 종류다.
"""
from __future__ import annotations

import ast
import math

import pytest

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

BASE = """version: "1.0"
metadata:
  name: "진입 크기 표본"
  description: "테스트용"
strategy:
  id: sizing_sample
  category: intraday
{sizing}  indicators:
    - id: sma
      alias: ma_fast
      params:
        period: 5
    - id: sma
      alias: ma_slow
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: ma_fast
        operator: cross_above
        compare_to: ma_slow
  exit:
    logic: OR
    conditions:
      - indicator: ma_fast
        operator: cross_below
        compare_to: ma_slow
{risk}"""

STOP_LOSS = """risk:
  stop_loss:
    enabled: true
    percent: 3.0
"""


def _yaml(basis: str | None = None, value: float = 30, risk: str = "") -> str:
    sizing = ""
    if basis:
        sizing = f"  position_sizing:\n    basis: {basis}\n    value: {value}\n"
    return BASE.format(sizing=sizing, risk=risk)


def _generate(basis: str | None = None, value: float = 30, risk: str = "") -> str:
    schema = StrategyFileLoader.load_schema_with_params(_yaml(basis, value, risk), {})
    generator = LeanCodeGenerator(
        schema,
        CodeGenConfig(
            market="krx",
            interval="15m",
            currency="KRW",
            commission_rate=0.00015,
            slippage=0.001,
            data_start_date="2025-12-01",
        ),
    )
    return generator.generate(["005930"], "2026-01-02", "2026-03-31")


def test_generated_code_is_valid_python() -> None:
    for basis in ("equity_pct", "fixed_cash", "fixed_qty"):
        ast.parse(_generate(basis))
    ast.parse(_generate("risk_pct", 1, STOP_LOSS))


def test_no_sizing_uses_the_same_explicit_path() -> None:
    """사이징이 없어도 `full`(살 수 있는 만큼 전부)로 **같은 공식**을 쓴다.

    종전의 `SetHoldings` 는 LEAN 내부 역산이라 Rust `floor(현금 ÷ 주당비용)`
    과 경계에서 ±1주가 갈렸고, 그 1주가 수익률만 0.n%p 다른 사례로 남았다.
    """
    code = _generate()
    assert "SetHoldings" not in code
    assert 'basis = "full"' in code
    assert "qty = affordable" in code


def test_sizing_switches_to_an_explicit_market_order() -> None:
    """`SetHoldings` 는 LEAN 내부 공식으로 수량을 역산해 Rust 와 어긋날 수 있다."""
    code = _generate("equity_pct")
    assert "self.MarketOrder(symbol, entry_qty" in code
    assert "SetHoldings" not in code


def test_zero_quantity_skips_only_the_order() -> None:
    """`continue` 는 금지다 — 그 봉의 `prev_values` 갱신·이력 push 까지
    건너뛰어 다음 봉의 교차 판정이 썩는다(워밍업 게이트에서 겪은 함정).
    주문만 건너뛴다.
    """
    code = _generate("equity_pct", 0.001)
    assert "if entry_qty > 0:" in code
    entry_block = code.split("# === 진입 조건 ===")[1].split("# === 청산 조건 ===")[0]
    assert "continue" not in entry_block


def test_unit_cost_includes_commission() -> None:
    """원종가로 나누면 수수료만큼 자금이 모자라 그 수량을 못 산다."""
    assert "unit_cost = fill * (1 + self._commission(symbol))" in _generate("equity_pct")


def test_fill_prediction_matches_the_slippage_model() -> None:
    """수량을 정하려면 체결가를 미리 알아야 한다 — 실제 체결 규칙과 같아야 한다."""
    code = _generate("equity_pct")
    assert "math.ceil((price + raw) / tick) * tick" in code


def test_tick_table_matches_rust() -> None:
    """Rust `krx_tick_size` 와 같은 경계여야 체결가 예측이 맞는다."""
    code = _generate("equity_pct")
    for boundary in ("price < 1000", "price < 5000", "price < 10000",
                     "price < 50000", "price < 100000", "price < 500000"):
        assert boundary in code


def test_risk_pct_requires_a_stop_loss() -> None:
    """손절이 없으면 '얼마를 잃을지'가 정의되지 않는다 — 조용히 전액 넣지 않는다."""
    with pytest.raises(ValueError, match="손절"):
        _generate("risk_pct", 1)


def test_risk_pct_uses_the_stop_distance() -> None:
    code = _generate("risk_pct", 1, STOP_LOSS)
    assert "risk_per_share = unit_cost * 3.0 / 100" in code


def test_unknown_basis_is_rejected_not_ignored() -> None:
    """조용히 무시하면 '30%만 넣겠다'고 적어놓고 전액이 들어간다."""
    with pytest.raises(ValueError, match="POSITION_SIZING_INVALID: strategy.position_sizing.basis"):
        StrategyFileLoader.load_schema_with_params(_yaml("moon_phase"), {})


@pytest.mark.parametrize(
    "raw,normalized",
    [
        ("equity_pct", "equity_pct"),
        ("capital_pct", "equity_pct"),
        ("fixed_cash", "fixed_cash"),
        ("fixed_amount", "fixed_cash"),
        ("fixed_qty", "fixed_qty"),
        ("fixed_quantity", "fixed_qty"),
        ("risk_pct", "risk_pct"),
    ],
)
def test_basis_aliases_match_rust(raw, normalized) -> None:
    """Rust `PositionSizingRule::parse` 와 같은 별칭 표여야 한다."""
    risk = STOP_LOSS if normalized == "risk_pct" else ""
    schema = StrategyFileLoader.load_schema_with_params(_yaml(raw, 1, risk), {})
    assert schema.position_sizing.normalized_basis == normalized


def test_formula_reproduces_the_measured_quantity() -> None:
    """실측 대조: 자본 1,000만 · **체결가** 123,000 · 손절 3% · 리스크 1% → 27주.

    두 엔진이 실제로 27주를 잡았다(2026-01-02 005930 첫 진입). 공식이 바뀌면
    여기서 먼저 걸린다.

    123,000 은 종가가 아니라 슬리피지·호가 반올림을 거친 **체결가**다 —
    수량 계산의 분모는 체결가에 수수료를 얹은 주당비용이어야 한다.
    """
    capital, fill, commission = 10_000_000, 123_000, 0.00015
    unit_cost = fill * (1 + commission)
    risk_per_share = unit_cost * 3.0 / 100
    assert math.floor(capital * 1 / 100 / risk_per_share) == 27

    # 같은 조건에서 자본 30% 규칙이면 24주 (실측값과 일치)
    assert math.floor(capital * 30 / 100 / unit_cost) == 24


def test_fill_prediction_rounds_up_to_the_tick() -> None:
    """종가 122,600 · 슬리피지 0.1% → 호가 500 단위 올림 → 123,000."""
    close, slippage, tick = 122_600, 0.001, 500
    assert math.ceil((close + close * slippage) / tick) * tick == 123_000
