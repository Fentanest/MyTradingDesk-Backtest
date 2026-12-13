from __future__ import annotations

from pathlib import Path

from lean_service_trades_call_support import load_trades


def load_normalized_trades(tmp_path: Path):
    result = {
        "orders": {
            "1": {
                "status": 3,
                "symbol": "aapl",
                "direction": 1,
                "quantity": -3,
                "price": 182.5,
                "time": "2024-05-01T22:30:00",
            }
        }
    }
    return load_trades(tmp_path, result, "5m", "us")
