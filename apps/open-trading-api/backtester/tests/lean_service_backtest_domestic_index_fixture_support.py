from __future__ import annotations

from datetime import datetime

from kis_backtest.models.market_data import IndexBar


def build_fake_domestic_index_bars() -> list[IndexBar]:
    return [
        IndexBar(time=datetime(2024, 5, 1), open=2600, high=2620, low=2590, close=2610, volume=0),
        IndexBar(time=datetime(2024, 5, 2), open=2610, high=2630, low=2605, close=2625, volume=0),
        IndexBar(time=datetime(2024, 5, 3), open=2625, high=2640, low=2620, close=2635, volume=0),
    ]
