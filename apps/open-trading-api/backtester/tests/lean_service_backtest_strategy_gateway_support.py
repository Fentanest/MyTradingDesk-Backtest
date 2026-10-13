from __future__ import annotations

from lean_service_backtest_gateway_fixture_support import read_fake_strategy_yaml


class FakeStrategyYamlGatewayMixin:
    async def fetch_strategy_yaml(self, strategy_id: str) -> str:
        return read_fake_strategy_yaml(strategy_id)
