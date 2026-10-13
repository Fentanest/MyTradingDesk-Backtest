from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_domestic_request_support import build_domestic_daily_request
from lean_service_perform_backtest_call_support import perform_backtest


async def perform_daily_backtest_result(monkeypatch: Any, tmp_path: Path) -> dict[str, Any]:
    service = build_backtest_service(tmp_path)
    request = build_domestic_daily_request()
    patch_successful_backtest(service, monkeypatch)
    return await perform_backtest(service, "job-daily", request)
