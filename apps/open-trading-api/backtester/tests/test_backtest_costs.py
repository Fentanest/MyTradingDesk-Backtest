"""비용 기본표 해석 — Rust `backtester::costs` 와 같은 사례표로 같은 결과를 낸다."""

import json
import math
from pathlib import Path
from types import SimpleNamespace

import pytest
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.costs import (
    CostResolutionError,
    load_cost_table,
    resolve_costs,
    resolve_kr_costs,
)

FIXTURES = Path(__file__).parent / "fixtures"
CASES = json.loads((FIXTURES / "backtest_cost_cases.json").read_text())
FEE_CASES = json.loads((FIXTURES / "backtest_cost_fee_cases.json").read_text())
TEMPLATE = Path(__file__).resolve().parents[1] / "templates" / "sma_crossover.kis.yaml"


def _resolve(case: dict):
    return resolve_costs(
        load_cost_table(),
        market=case.get("market", "kr"),
        us_catalog=case.get("us_catalog", {}),
        broker=case["input"].get("broker"),
        venue=case["venue"],
        instruments=case["symbols"],
        symbols=list(case["symbols"]),
        start_date=case["start_date"],
        end_date=case["end_date"],
        commission_rate=case["input"].get("commission_rate"),
        tax_rate=case["input"].get("tax_rate"),
        slippage=case["input"].get("slippage"),
    )


@pytest.mark.parametrize("case", CASES, ids=[case["name"] for case in CASES])
def test_shared_cases_match_rust_resolver(case: dict) -> None:
    if "error" in case:
        with pytest.raises(CostResolutionError, match=f"^{case['error']}"):
            _resolve(case)
        return
    got = _resolve(case)
    want = case["expect"]
    assert got.currency == ("USD" if case.get("market") == "us" else "KRW")
    assert got.commission_rates == want["commission_rates"]
    assert got.slippage == want["slippage"]
    assert got.tax_rate_input == want["tax_rate"]
    assert got.fee_schedule == want["fee_schedule"]
    for symbol, checks in want["sell_taxes_on"].items():
        for day, pair in checks.items():
            assert got.sell_taxes(symbol, day) == tuple(pair), (symbol, day)
    if "products" in want:
        assert got.sell_tax_schedule == {}
        assert got.us_sell_fees["products"] == want["products"]
        assert got.us_sell_fees["status"] == want["status"]
        for row in want["us_fee_units"]:
            assert got.us_sell_fee_units(row["symbol"], row["date"], row["gross_units"], row["quantity"], row["scale"]) == row["fee"]


def test_unreadable_table_refuses_instead_of_zero(tmp_path: Path) -> None:
    broken = tmp_path / "table.json"
    broken.write_text("{", encoding="utf-8")
    with pytest.raises(CostResolutionError, match="^COST_TABLE_UNAVAILABLE"):
        load_cost_table(broken)
    with pytest.raises(CostResolutionError, match="^COST_TABLE_UNAVAILABLE"):
        load_cost_table(tmp_path / "missing.json")


def test_us_table_validation_matches_rust(tmp_path: Path) -> None:
    table = load_cost_table()
    table["us_sell_fees"]["finra_taf"][0]["to"] = "2011-06-29"
    path = tmp_path / "gap.json"
    path.write_text(json.dumps(table))
    with pytest.raises(CostResolutionError, match="^COST_TABLE_INVALID"):
        load_cost_table(path)
    table = load_cost_table()
    table["us_sell_fees"]["sec_rounding"]["mode"] = "down"
    path.write_text(json.dumps(table))
    with pytest.raises(CostResolutionError, match="^COST_TABLE_UNSUPPORTED"):
        load_cost_table(path)


def test_lean_cost_entry_point_retains_market_guard() -> None:
    from lean_backend.schemas import BacktestRunRequest
    from lean_backend.service import LeanBacktestError, resolve_lean_costs

    request = BacktestRunRequest(strategy_id="sma_crossover", symbols=["AAPL"], start_date="2026-04-01", end_date="2026-04-02")
    with pytest.raises(LeanBacktestError, match="^LEAN_MARKET_CONTEXT_UNSUPPORTED"):
        resolve_lean_costs(request, {})


def _generated_fee_model(config: CodeGenConfig):
    """생성된 LEAN 수수료 모델 코드를 QuantConnect 대역으로 실행한다."""
    schema = StrategyFileLoader.load_schema_with_params(TEMPLATE)
    source = LeanCodeGenerator(schema, config=config)._generate_fee_model()
    namespace = {
        "math": math,
        "krx_tick_size": krx_tick_size,
        "FeeModel": object,
        "OrderFee": lambda cash: cash,
        "CashAmount": lambda amount, currency: amount,
        "OrderDirection": SimpleNamespace(Buy=0, Sell=1),
    }
    exec(source, namespace)
    return namespace["CustomFeeModel"]


@pytest.mark.parametrize("case", FEE_CASES, ids=[case["name"] for case in FEE_CASES])
def test_lean_fee_model_matches_shared_fee_cases(case: dict) -> None:
    """Rust `fee_cases_match_lean_fee_model` 과 같은 사례: 같은 체결에 같은 원 단위 비용."""
    instruments = {case["symbol"]: {"market": case["market"], "product": case["product"]}}
    costs = resolve_kr_costs(
        load_cost_table(), broker=case["broker"], venue=case["venue"], instruments=instruments,
        symbols=[case["symbol"]], start_date=case["date"], end_date=case["date"],
        commission_rate=None, tax_rate=None, slippage=None,
    )
    config = CodeGenConfig(
        market="krx", krx_instruments=instruments,
        commission_rates=costs.commission_rates, sell_tax_schedule=costs.sell_tax_schedule,
    )
    fee_model_class = _generated_fee_model(config)
    commissions, schedule = LeanCodeGenerator(
        StrategyFileLoader.load_schema_with_params(TEMPLATE), config=config
    )._fee_tables()
    model = fee_model_class(case["market"], case["product"], commissions[case["symbol"]], schedule[case["symbol"]])
    bar = SimpleNamespace(Time=SimpleNamespace(strftime=lambda _fmt: case["date"]))
    parameters = SimpleNamespace(
        Order=SimpleNamespace(Direction=0 if case["side"] == "buy" else 1, Quantity=case["quantity"]),
        Security=SimpleNamespace(Price=case["price"], GetLastData=lambda: bar),
    )
    assert model.GetOrderFee(parameters) == case["fee"]


def test_generated_algorithm_embeds_per_symbol_costs() -> None:
    schema = StrategyFileLoader.load_schema_with_params(TEMPLATE)
    config = CodeGenConfig(
        market="krx",
        krx_instruments={"005930": {"market": "KOSPI", "product": "STOCK"}},
        commission_rates={"005930": 0.00015},
        sell_tax_schedule={"005930": [{"from": "2025-12-29", "to": None, "securities_tax": 0.0005, "rural_tax": 0.0015}]},
    )
    code = LeanCodeGenerator(schema, config=config).generate(["005930"], "2026-01-02", "2026-03-31")
    assert "self.commission_rates = {'005930': 0.00015}" in code
    assert "self.sell_tax_schedule = {'005930': [('2025-12-29', '9999-12-31', 0.0005, 0.0015)]}" in code
    assert "unit_cost = fill * (1 + self._commission(symbol))" in code


def test_mcp_and_smoke_runner_forward_broker() -> None:
    """MCP·검증 러너도 화면처럼 증권사를 실어 보낸다(없으면 서버가 수수료를 정할 수 없다)."""
    from kis_mcp.tools.backtest import _prepare_custom_request
    from validation.run_intraday_smoke_manifest import build_smoke_plan

    _, payload = _prepare_custom_request(
        yaml_content=TEMPLATE.read_text(encoding="utf-8"), symbols=["005930"], start_date="2026-01-02",
        end_date="2026-03-31", interval="1d", initial_capital=10_000_000, broker="toss",
        commission_rate=None, tax_rate=None, slippage=None,
    )
    assert payload["broker"] == "toss" and "commission_rate" not in payload
    manifest = {"backtest_smoke_runs": [{"strategy_id": "sma_crossover", "signal_timeframe": "1d", "symbols": ["005930"]}]}
    plan = build_smoke_plan(
        manifest, base_url="http://127.0.0.1:9", mode="prod", start_date="2026-01-02", end_date="2026-03-31",
        initial_capital=10_000_000, commission_rate=None, tax_rate=None, slippage=None, broker="ls",
    )
    assert plan["backtest_smoke_runs"][0]["payload"]["broker"] == "ls"


def test_krw_fee_statistic_keeps_actual_lean_charge() -> None:
    from kis_backtest.lean.result_formatter import parse_lean_value

    # Actual original of lean-20261103164024-2a8cdecb; the older parser lost this.
    assert parse_lean_value("₩776462.00") == 776462.0
