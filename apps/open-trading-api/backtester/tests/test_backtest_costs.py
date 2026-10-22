"""비용 기본표 해석 — Rust `backtester::costs` 와 같은 사례표로 같은 결과를 낸다."""

import json
from pathlib import Path

import pytest
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.costs import CostResolutionError, load_cost_table, resolve_kr_costs

CASES = json.loads((Path(__file__).parent / "fixtures" / "backtest_cost_cases.json").read_text())


@pytest.mark.parametrize("case", CASES, ids=[case["name"] for case in CASES])
def test_shared_cases_match_rust_resolver(case: dict) -> None:
    kwargs = dict(
        venue=case["venue"],
        instruments=case["symbols"],
        symbols=list(case["symbols"]),
        commission_rate=case["input"].get("commission_rate"),
        tax_rate=case["input"].get("tax_rate"),
        slippage=case["input"].get("slippage"),
    )
    if "error" in case:
        with pytest.raises(CostResolutionError, match=f"^{case['error']}"):
            resolve_kr_costs(load_cost_table(), **kwargs)
        return
    got = resolve_kr_costs(load_cost_table(), **kwargs)
    want = case["expect"]
    assert got.commission_rate == want["commission_rate"]
    assert got.slippage == want["slippage"]
    assert got.tax_rate_input == want["tax_rate"]
    assert got.fee_schedule == want["fee_schedule"]
    assert got.sell_tax_rates == want["sell_tax_rates"]


def test_unreadable_table_refuses_instead_of_zero(tmp_path: Path) -> None:
    broken = tmp_path / "table.json"
    broken.write_text("{", encoding="utf-8")
    with pytest.raises(CostResolutionError, match="^COST_TABLE_UNAVAILABLE"):
        load_cost_table(broken)
    with pytest.raises(CostResolutionError, match="^COST_TABLE_UNAVAILABLE"):
        load_cost_table(tmp_path / "missing.json")


def test_lean_fee_model_takes_each_symbols_sell_tax() -> None:
    """LEAN 코드: 종목별 매도세가 CustomFeeModel 에 들어간다(ETF 0)."""
    template = Path(__file__).resolve().parents[1] / "templates" / "sma_crossover.kis.yaml"
    schema = StrategyFileLoader.load_schema_with_params(template)
    config = CodeGenConfig(
        market="krx",
        krx_instruments={
            "005930": {"market": "KOSPI", "product": "STOCK"},
            "069500": {"market": "KOSPI", "product": "ETF"},
        },
        sell_tax_rates={"005930": 0.002, "069500": 0.0},
    )
    code = LeanCodeGenerator(schema, config=config).generate(
        ["005930", "069500"], "2026-01-02", "2026-03-31"
    )
    assert "self.sell_tax_rates = {'005930': 0.002, '069500': 0.0}" in code
    assert "math.floor(value * self.tax_rate)" in code
    assert 'self.sell_tax_rates.get(symbol.Value, 0.002)' in code
