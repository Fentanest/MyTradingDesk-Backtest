from __future__ import annotations

from kis_mcp.tools import backtest


def run_sample_optimize():
    return backtest.run_optimize(
        strategy_id="sma_crossover",
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-12-31",
        parameters=[
            {"name": "fast_period", "min": 5, "max": 10, "step": 5},
            {"name": "slow_period", "min": 20, "max": 30, "step": 10},
        ],
        search_type="grid",
    )
