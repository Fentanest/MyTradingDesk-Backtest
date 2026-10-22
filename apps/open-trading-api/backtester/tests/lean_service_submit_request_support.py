from __future__ import annotations

from lean_backend.schemas import BacktestRunRequest


def build_submit_request() -> BacktestRunRequest:
    return BacktestRunRequest(
        strategy_id="sma_crossover",
        symbols=["005930"],
        start_date="2024-05-01",
        end_date="2024-05-03",
        broker="kiwoom",
    )
