from __future__ import annotations

from pathlib import Path

import pytest
from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_us_request_support import build_us_daily_request


@pytest.mark.asyncio
async def test_service_perform_backtest_executes_us_regular_daily(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_backtest_service(tmp_path)
    request = build_us_daily_request()
    patch_successful_backtest(service, monkeypatch)

    result = await service._perform_backtest("job-us", request)
    assert result["assumptions"]["market"] == "us"
    assert result["assumptions"]["session"] == "regular"
    assert result["assumptions"]["sell_tax_schedule"] == {}
    assert result["assumptions"]["us_sell_fees"]["status"]["AAPL"] == "unknown"
