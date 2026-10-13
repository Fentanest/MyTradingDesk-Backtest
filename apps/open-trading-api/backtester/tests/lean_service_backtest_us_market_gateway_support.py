from __future__ import annotations

from datetime import date

from kis_backtest.models.market_data import Bar

from lean_service_backtest_gateway_fixture_support import build_fake_us_daily_bars


class FakeUsMarketDataGatewayMixin:
    async def fetch_us_daily(
        self, symbol: str, start_date: date, end_date: date, mode: str
    ) -> list[Bar]:
        return build_fake_us_daily_bars()
