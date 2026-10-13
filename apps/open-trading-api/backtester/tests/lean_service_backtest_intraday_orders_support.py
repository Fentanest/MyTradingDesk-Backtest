from __future__ import annotations


def build_fake_intraday_orders() -> dict[str, object]:
    return {
        "1": {
            "status": 3,
            "symbol": {"value": "005930"},
            "direction": 0,
            "quantity": 10,
            "price": 100000,
            "time": "2024-05-01T09:00:00",
        },
        "2": {
            "status": 3,
            "symbol": {"value": "005930"},
            "direction": 1,
            "quantity": 10,
            "price": 101500,
            "time": "2024-05-01T09:10:00",
        },
    }
