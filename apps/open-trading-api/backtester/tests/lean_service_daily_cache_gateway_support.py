from __future__ import annotations

from datetime import date

from kis_backtest.models.market_data import Bar


class CacheOnlyDailyGateway:
    async def fetch_domestic_daily(
        self, symbol: str, start_date: date, end_date: date, mode: str
    ) -> list[Bar]:
        raise AssertionError("gateway should not be called when daily cache covers the range")
