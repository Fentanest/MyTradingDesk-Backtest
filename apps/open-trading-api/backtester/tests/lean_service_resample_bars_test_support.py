from __future__ import annotations

from datetime import datetime

from kis_backtest.models.market_data import Bar
from lean_backend.service import resample_bars


def resample_six_one_minute_bars_to_five_minutes():
    source = [
        Bar(
            time=datetime(2024, 5, 1, 9, minute),
            open=100 + minute,
            high=101 + minute,
            low=99 + minute,
            close=100.5 + minute,
            volume=10,
        )
        for minute in range(6)
    ]
    return resample_bars(source, "5m")
