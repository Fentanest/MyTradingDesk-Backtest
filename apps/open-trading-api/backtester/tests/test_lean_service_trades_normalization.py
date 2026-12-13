from __future__ import annotations

from pathlib import Path

from lean_service_trades_load_support import load_normalized_trades


def test_load_trades_normalizes_symbol_direction_and_quantity_fields(tmp_path: Path) -> None:
    trades = load_normalized_trades(tmp_path)

    assert trades == [
        {
            "symbol": "AAPL",
            "direction": "Sell",
            "quantity": 3,
            "price": 182.5,
            "time": "2024-05-01T18:30:00-04:00",
        }
    ]
