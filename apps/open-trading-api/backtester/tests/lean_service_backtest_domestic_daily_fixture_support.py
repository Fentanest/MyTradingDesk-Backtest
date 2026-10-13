from __future__ import annotations

from datetime import datetime

from kis_backtest.models.market_data import Bar


def build_fake_domestic_daily_bars() -> list[Bar]:
    return [
        Bar(time=datetime(2024, 5, 1), open=100, high=103, low=99, close=101, volume=1000),
        Bar(time=datetime(2024, 5, 2), open=101, high=104, low=100, close=103, volume=1200),
        Bar(time=datetime(2024, 5, 3), open=103, high=105, low=101, close=104, volume=1300),
    ]
