from __future__ import annotations

from datetime import date
from pathlib import Path

import pytest

from lean_service_daily_cache_load_support import load_cached_daily_bars


@pytest.mark.asyncio
async def test_load_or_fetch_krx_daily_slices_cached_range(tmp_path: Path) -> None:
    bars = await load_cached_daily_bars(tmp_path)

    assert [bar.time.strftime("%Y-%m-%d") for bar in bars] == ["2024-05-02", "2024-05-03"]
    assert bars[-1].close == 103
