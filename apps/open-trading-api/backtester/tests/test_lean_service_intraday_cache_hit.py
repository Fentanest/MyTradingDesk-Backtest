from __future__ import annotations

from datetime import date
from pathlib import Path

import pytest

from lean_service_intraday_cache_load_support import load_cached_intraday_bars


@pytest.mark.asyncio
async def test_load_or_fetch_krx_intraday_uses_cached_minute_file(tmp_path: Path) -> None:
    bars = await load_cached_intraday_bars(tmp_path)

    assert len(bars) == 2
