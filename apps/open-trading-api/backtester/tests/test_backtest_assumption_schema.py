from lean_backend.costs import ResolvedCosts
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import build_backtest_assumptions, resolve_lean_costs


def test_lean_krx_result_records_the_cross_engine_assumption_contract() -> None:
    request = BacktestRunRequest(
        strategy_id="sma_crossover",
        symbols=["005930"],
        start_date="2026-01-01",
        end_date="2026-01-31",
        interval="15m",
        market="kr",
        session="J",
        venue="krx",
        initial_capital=10_000_000,
        commission_rate=0.00015,
        tax_rate=0.002,
        slippage=0.001,
    )

    costs = resolve_lean_costs(request, {"005930": {"market": "KOSPI", "product": "STOCK"}})
    assumptions = build_backtest_assumptions(request, "krx", costs)

    # Rust BacktestAssumptions 와 같은 비용 필드: 사용자 입력·종목별 적용값.
    assert assumptions["broker"] is None
    assert assumptions["commission_rate"] == 0.00015
    assert assumptions["commission_rates"] == {"005930": 0.00015}
    assert assumptions["tax_rate"] == 0.002
    assert assumptions["sell_tax_schedule"] == {
        "005930": [{"from": None, "to": None, "securities_tax": 0.002, "rural_tax": 0.0}]
    }
    assert assumptions["us_sell_fees"] is None
    assert assumptions["slippage"] == 0.001
    assert assumptions["fee_schedule"] == "user_explicit_rates"
    assert assumptions["market"] == "kr"
    assert assumptions["session"] == "J"
    assert assumptions["venue"] == "krx"
    assert assumptions["symbols"] == ["005930"]
    assert assumptions["fill_model"] == "quantconnect_lean"


def test_lean_us_assumptions_describe_the_regular_session_actually_run() -> None:
    request = BacktestRunRequest(
        strategy_id="sma_crossover",
        symbols=["AAPL"],
        start_date="2026-01-01",
        end_date="2026-01-31",
        interval="1d",
    )

    costs = ResolvedCosts(None, 0.0, {}, 0.0, None, {}, "user_explicit_rates")
    assumptions = build_backtest_assumptions(request, "us", costs)

    assert assumptions["market"] == "us"
    assert assumptions["session"] == "regular"
    assert assumptions["venue"] == "us"


def test_request_messages_keep_required_inputs_and_date_equality() -> None:
    import pytest
    from pydantic import ValidationError
    base = dict(strategy_id="fixture", symbols=["005930"], start_date="2026-01-02", end_date="2026-01-02")
    assert BacktestRunRequest(**base).start_date == "2026-01-02"
    for change, message in [
        ({"symbols": []}, "종목을 하나 이상 선택해 주세요."),
        ({"strategy_id": ""}, "전략을 선택하거나 전략 파일을 올려 주세요."),
        ({"end_date": "2026-01-01"}, "종료일은 시작일과 같거나 이후여야 합니다."),
    ]:
        with pytest.raises(ValidationError) as error:
            BacktestRunRequest(**(base | change))
        assert message in str(error.value)
