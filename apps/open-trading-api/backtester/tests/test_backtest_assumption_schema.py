from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import build_backtest_assumptions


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

    assumptions = build_backtest_assumptions(request, "krx")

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

    assumptions = build_backtest_assumptions(request, "us")

    assert assumptions["market"] == "us"
    assert assumptions["session"] == "regular"
    assert assumptions["venue"] == "us"
