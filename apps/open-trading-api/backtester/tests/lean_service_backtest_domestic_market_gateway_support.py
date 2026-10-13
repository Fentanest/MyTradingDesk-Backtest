from __future__ import annotations

from datetime import date

from kis_backtest.models.market_data import Bar, IndexBar

from lean_service_backtest_domestic_intraday_fixture_support import DomesticMinuteFetchResult
from lean_service_backtest_gateway_fixture_support import (
    build_fake_domestic_daily_bars,
    build_fake_domestic_index_bars,
    build_fake_domestic_intraday_result,
)


class FakeDomesticMarketDataGatewayMixin:
    async def fetch_domestic_daily(
        self, symbol: str, start_date: date, end_date: date, mode: str
    ) -> list[Bar]:
        # 모의 제거 이후 서비스는 항상 실전 모드로 시세를 요청한다.
        assert mode == "prod"
        return build_fake_domestic_daily_bars()

    async def fetch_domestic_intraday_day(
        self, symbol: str, trading_date: date, mode: str
    ) -> DomesticMinuteFetchResult:
        return build_fake_domestic_intraday_result(trading_date)

    async def fetch_domestic_index_daily(
        self, index_code: str, start_date: date, end_date: date, mode: str
    ) -> list[IndexBar]:
        assert index_code == "0001"
        return build_fake_domestic_index_bars()
