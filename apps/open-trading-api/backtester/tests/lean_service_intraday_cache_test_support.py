from __future__ import annotations

from pathlib import Path

from lean_backend.historical_store import HistoricalCandleStore
from lean_service_intraday_cache_gateway_support import CacheOnlyIntradayGateway
from lean_service_service_builder_support import build_test_service


def build_intraday_cache_service(tmp_path: Path):
    return build_test_service(
        tmp_path,
        gateway=CacheOnlyIntradayGateway(),
        candle_store=HistoricalCandleStore(tmp_path / "data", "http://core.test"),
    )
