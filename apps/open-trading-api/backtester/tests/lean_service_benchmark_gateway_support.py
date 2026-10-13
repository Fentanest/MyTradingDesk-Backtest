from __future__ import annotations

from datetime import date

from kis_backtest.models.market_data import IndexBar
from lean_backend.gateway_client import GatewayClientError

from lean_service_backtest_gateway_support import FakeGateway


class FakeGatewayBenchmarkFailure(FakeGateway):
    async def fetch_domestic_index_daily(
        self, index_code: str, start_date: date, end_date: date, mode: str
    ) -> list[IndexBar]:
        raise GatewayClientError("벤치마크 rate limit")
