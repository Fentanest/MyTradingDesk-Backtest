from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_us_request_support import build_us_daily_request


@pytest.mark.asyncio
async def test_service_perform_backtest_us_daily_returns_interval_and_no_benchmark(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_backtest_service(tmp_path)
    request = build_us_daily_request()
    patch_successful_backtest(service, monkeypatch)

    result = await service._perform_backtest("job-us", request)

    assert result["interval"] == "1d"
    assert result["benchmark_curve"] is None
