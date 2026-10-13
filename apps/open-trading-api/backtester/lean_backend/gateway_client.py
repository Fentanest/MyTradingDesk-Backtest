"""LEAN control-plane gateway client.

P4b removed every historical market-data request from this module. Strategy
documents still cross API Gateway, while confirmed OHLCV is owned by
``HistoricalCandleStore``. Keeping dormant broker chart helpers was rejected
because E5 scans executable entrypoints and future callers could reopen them.
"""

from __future__ import annotations

import json
from urllib.parse import quote

import httpx


class GatewayClientError(RuntimeError):
    """Raised when an API Gateway control-plane request fails."""


class GatewayClient:
    def __init__(self, base_url: str, timeout: float = 60.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self.user_id = "lean-backtester"

    async def fetch_strategy_yaml(self, strategy_id: str) -> str:
        async with httpx.AsyncClient(timeout=self.timeout) as client:
            response = await client.get(
                f"{self.base_url}/api/strategies/{quote(strategy_id)}/yaml"
            )
            response.raise_for_status()
            content_type = response.headers.get("content-type", "").lower()
            raw = response.text
            if "application/json" not in content_type and not raw.lstrip().startswith("{"):
                return raw

            try:
                payload = response.json()
            except ValueError as exc:
                raise GatewayClientError(
                    "strategy yaml endpoint returned invalid JSON"
                ) from exc

            if isinstance(payload, dict):
                data = payload.get("data")
                if isinstance(data, dict):
                    yaml_value = data.get("yaml")
                    if isinstance(yaml_value, str) and yaml_value.strip():
                        return yaml_value
                yaml_value = payload.get("yaml")
                if isinstance(yaml_value, str) and yaml_value.strip():
                    return yaml_value

            raise GatewayClientError(
                "strategy yaml endpoint returned unexpected payload: "
                f"{json.dumps(payload, ensure_ascii=False)[:240]}"
            )
