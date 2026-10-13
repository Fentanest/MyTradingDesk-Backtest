from __future__ import annotations

from datetime import date


async def request_cached_intraday_bars(service):
    return await service._load_or_fetch_krx_intraday(
        "005930",
        date(2024, 5, 1),
        date(2024, 5, 1),
        "5m",
        "vps",
    )
