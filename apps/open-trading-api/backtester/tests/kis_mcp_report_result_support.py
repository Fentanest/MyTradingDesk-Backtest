from __future__ import annotations


def build_completed_report_result() -> dict[str, object]:
    return {
        "strategy_name": "sma_crossover",
        "symbols": ["005930"],
        "start_date": "2024-01-01",
        "end_date": "2024-12-31",
        "initial_capital": 10_000_000,
        "final_capital": 11_200_000,
        "net_profit": 1_200_000,
        "net_profit_percent": 12.0,
        "metrics": {
            "basic": {"total_return": 12.0, "annual_return": 11.5, "max_drawdown": -4.3},
            "risk": {"sharpe_ratio": 1.2, "sortino_ratio": 1.7},
            "trading": {"total_orders": 8, "win_rate": 62.5, "profit_loss_ratio": 1.8},
        },
    }
