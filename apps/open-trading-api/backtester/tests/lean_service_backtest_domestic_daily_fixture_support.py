from __future__ import annotations

from datetime import datetime, timedelta

from kis_backtest.models.market_data import Bar


def build_fake_domestic_daily_bars() -> list[Bar]:
    # sma_crossover(느린 SMA 20)가 끝내 계산되지 않아 거절되지 않도록 요청 시작 전 확보 일봉을 둔다.
    o, h, l, c, v = (100,103,99,101,1000)
    warmup = [Bar(time=datetime(2024, 5, 1) - timedelta(days=24 - i), open=o, high=h, low=l, close=c, volume=v)
              for i in range(24)]
    return warmup + [
        Bar(time=datetime(2024, 5, 1), open=100, high=103, low=99, close=101, volume=1000),
        Bar(time=datetime(2024, 5, 2), open=101, high=104, low=100, close=103, volume=1200),
        Bar(time=datetime(2024, 5, 3), open=103, high=105, low=101, close=104, volume=1300),
    ]
