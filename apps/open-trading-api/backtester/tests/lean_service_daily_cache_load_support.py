from __future__ import annotations

from pathlib import Path

from lean_service_daily_cache_request_support import request_cached_daily_bars
from lean_service_daily_cache_seed_support import seed_daily_cache
from lean_service_daily_cache_test_support import build_daily_cache_service


async def load_cached_daily_bars(tmp_path: Path):
    service = build_daily_cache_service(tmp_path)
    seed_daily_cache(service)
    return await request_cached_daily_bars(service)
