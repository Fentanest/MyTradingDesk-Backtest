from __future__ import annotations

from datetime import datetime

from kis_backtest.models.market_data import Bar


def build_fake_us_daily_bars() -> list[Bar]:
    return [
        Bar(time=datetime(2024, 5, 1), open=10, high=11, low=9, close=10.5, volume=100),
        Bar(time=datetime(2024, 5, 2), open=10.5, high=11.5, low=10, close=11.2, volume=120),
    ]
