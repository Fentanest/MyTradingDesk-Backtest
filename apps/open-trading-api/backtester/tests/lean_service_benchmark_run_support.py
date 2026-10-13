from __future__ import annotations

from typing import Any

from lean_backend.service import LeanBacktestService

from lean_service_backtest_daily_run_patch_support import (
    install_daily_executor_run_success,
)
from lean_service_perform_backtest_call_support import perform_backtest
from lean_service_ready_bypass_support import install_ready_bypass


async def run_benchmark_failure_backtest(
    service: LeanBacktestService, monkeypatch: Any, job_id: str, request
) -> tuple[dict[str, Any], dict[str, Any] | None]:
    install_ready_bypass(service, monkeypatch)
    install_daily_executor_run_success(monkeypatch)
    result = await perform_backtest(service, job_id, request)
    status = await service.get_status(job_id)
    return result, status
