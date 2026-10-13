from __future__ import annotations

from pathlib import Path

from lean_service_intraday_cache_request_support import request_cached_intraday_bars
from lean_service_intraday_cache_seed_support import seed_intraday_minute_cache
from lean_service_intraday_cache_test_support import build_intraday_cache_service


async def load_cached_intraday_bars(tmp_path: Path):
    service = build_intraday_cache_service(tmp_path)
    seed_intraday_minute_cache(service)
    return await request_cached_intraday_bars(service)
