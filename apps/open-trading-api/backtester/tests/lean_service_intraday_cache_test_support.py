from __future__ import annotations

from pathlib import Path

import httpx

from lean_backend.historical_store import HistoricalCandleStore
from lean_service_intraday_cache_gateway_support import CacheOnlyIntradayGateway
from lean_service_service_builder_support import build_test_service


def build_intraday_cache_service(tmp_path: Path):
    return build_test_service(
        tmp_path,
        gateway=CacheOnlyIntradayGateway(),
        candle_store=HistoricalCandleStore(tmp_path / "data", "http://core.test", transport=httpx.MockTransport(
            lambda _request: httpx.Response(200, json={
                "state": "confirmed_open", "official_schedule": {"date_admissible": True},
                "proof": {"official": {"entry": {"resolved_windows": [
                    {"code": "opening_auction", "emission": "SinglePrintAtBoundary", "start": 32400, "end": 32401},
                    {"code": "regular", "emission": "Continuous", "start": 32400, "end": 32700},
                ]}}},
            }))),
    )
