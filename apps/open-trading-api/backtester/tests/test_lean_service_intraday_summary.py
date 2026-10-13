from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_intraday_backtest_support import build_intraday_backtest_service
from lean_service_intraday_completion_support import patch_intraday_backtest_success
from lean_service_intraday_request_support import build_intraday_yaml_request


@pytest.mark.asyncio
async def test_service_perform_backtest_intraday_returns_summary_payload(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_intraday_backtest_service(tmp_path)
    request = build_intraday_yaml_request()
    patch_intraday_backtest_success(service, monkeypatch)

    result = await service._perform_backtest("job-intraday", request)

    assert result["interval"] == "5m"
    assert result["benchmark_curve"] is None
    assert result["trades_count"] == 2
