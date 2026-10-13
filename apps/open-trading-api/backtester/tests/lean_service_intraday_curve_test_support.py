from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_intraday_backtest_support import build_intraday_backtest_service
from lean_service_intraday_completion_support import patch_intraday_backtest_success
from lean_service_intraday_request_support import build_intraday_yaml_request
from lean_service_perform_backtest_call_support import perform_backtest


async def perform_intraday_backtest_result(monkeypatch: Any, tmp_path: Path) -> dict[str, Any]:
    service = build_intraday_backtest_service(tmp_path)
    request = build_intraday_yaml_request()
    patch_intraday_backtest_success(service, monkeypatch)
    return await perform_backtest(service, "job-intraday", request)
