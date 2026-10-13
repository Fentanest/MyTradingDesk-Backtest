from __future__ import annotations

from lean_service_backtest_domestic_market_gateway_support import (
    FakeDomesticMarketDataGatewayMixin,
)
from lean_service_backtest_us_market_gateway_support import FakeUsMarketDataGatewayMixin


class FakeMarketDataGatewayMixin(
    FakeDomesticMarketDataGatewayMixin, FakeUsMarketDataGatewayMixin
):
    pass
