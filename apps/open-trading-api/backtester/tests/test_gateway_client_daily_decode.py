"""P4b historical boundary for the LEAN GatewayClient."""

from lean_backend.gateway_client import GatewayClient


def test_gateway_client_has_no_domestic_daily_history_entrypoint() -> None:
    assert not hasattr(GatewayClient, "fetch_domestic_daily")
