from __future__ import annotations

from pathlib import Path

from lean_service_trades_call_support import load_trades
from lean_service_trades_test_support import build_order_result


def load_trades_from_order_list(tmp_path: Path):
    result = build_order_result(
        {
            "status": 3,
            "symbol": {"value": "005930"},
            "direction": 0,
            "quantity": 10,
            "price": 100000,
            "time": "2024-05-01T09:00:00",
        },
        {
            "status": 1,
            "symbol": {"value": "000660"},
            "direction": 1,
            "quantity": 5,
            "price": 200000,
            "time": "2024-05-01T09:05:00",
        },
        "ignored",
    )
    return load_trades(tmp_path, result, "5m", "krx")
