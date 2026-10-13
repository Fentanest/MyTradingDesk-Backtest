from __future__ import annotations

from httpx import Response

from lean_app_default_client_support import build_default_test_client


def submit_backtest_run_response() -> Response:
    client = build_default_test_client()
    return client.post(
        "/api/backtest/run",
        json={
            "strategy_id": "sma_crossover",
            "symbols": ["005930"],
            "start_date": "2024-05-01",
            "end_date": "2024-05-03",
        },
    )
