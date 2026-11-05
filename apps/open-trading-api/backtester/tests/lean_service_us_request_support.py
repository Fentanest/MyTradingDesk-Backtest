from __future__ import annotations

from lean_backend.schemas import BacktestRunRequest


def build_us_daily_request() -> BacktestRunRequest:
    return BacktestRunRequest(
        strategy_id="sma_crossover",
        symbols=["AAPL"],
        market="us",
        session="regular",
        broker="kiwoom",
        start_date="2024-05-01",
        end_date="2024-05-02",
        interval="1d",
        initial_capital=1_000_000,
        mode="mock",
    )
