from __future__ import annotations

from pathlib import Path

from lean_service_trades_load_support import load_trades_from_order_list


def test_load_trades_keeps_only_filled_orders_from_list_payload(tmp_path: Path) -> None:
    trades = load_trades_from_order_list(tmp_path)

    assert trades == [
        {
            "symbol": "005930",
            "direction": "Buy",
            "quantity": 10,
            "price": 100000.0,
            "time": "2024-05-01T18:00:00+09:00",
        }
    ]
