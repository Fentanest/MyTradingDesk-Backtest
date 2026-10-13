from __future__ import annotations

from pathlib import Path

from lean_backend.historical_store import HistoricalCandleStore
from lean_service_daily_cache_gateway_support import CacheOnlyDailyGateway
from lean_service_service_builder_support import build_test_service


def build_daily_cache_service(tmp_path: Path):
    return build_test_service(
        tmp_path,
        gateway=CacheOnlyDailyGateway(),
        candle_store=HistoricalCandleStore(tmp_path / "data", "http://core.test"),
    )
