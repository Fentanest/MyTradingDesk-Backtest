from __future__ import annotations

from datetime import datetime, timedelta

from kis_backtest.models.market_data import Bar


def build_fake_us_daily_bars() -> list[Bar]:
    # sma_crossover(느린 SMA 20)가 끝내 계산되지 않아 거절되지 않도록 요청 시작 전 확보 일봉을 둔다.
    o, h, l, c, v = (10,11,9,10.5,100)
    warmup = [Bar(time=datetime(2024, 5, 1) - timedelta(days=24 - i), open=o, high=h, low=l, close=c, volume=v)
              for i in range(24)]
    return warmup + [
        Bar(time=datetime(2024, 5, 1), open=10, high=11, low=9, close=10.5, volume=100),
        Bar(time=datetime(2024, 5, 2), open=10.5, high=11.5, low=10, close=11.2, volume=120),
    ]
