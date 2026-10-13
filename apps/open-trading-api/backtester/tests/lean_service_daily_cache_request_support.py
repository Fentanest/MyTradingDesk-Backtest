from __future__ import annotations

from datetime import date


async def request_cached_daily_bars(service):
    return await service._load_or_fetch_krx_daily(
        "005930",
        date(2024, 5, 2),
        date(2024, 5, 3),
        "vps",
    )
