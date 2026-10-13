from __future__ import annotations

from datetime import date
from pathlib import Path

import pytest

from lean_service_intraday_cache_load_support import load_cached_intraday_bars


@pytest.mark.asyncio
async def test_load_or_fetch_krx_intraday_resamples_cached_minute_bars(tmp_path: Path) -> None:
    bars = await load_cached_intraday_bars(tmp_path)

    assert bars[0].time.strftime("%H:%M") == "09:00"
    assert bars[1].time.strftime("%H:%M") == "09:05"
    assert bars[1].close == 106.0
