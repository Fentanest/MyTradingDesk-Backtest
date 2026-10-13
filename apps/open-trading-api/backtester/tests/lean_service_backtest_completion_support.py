from __future__ import annotations

from lean_backend.service import LeanBacktestService

from lean_service_backtest_daily_run_patch_support import (
    install_daily_executor_run_success,
)
from lean_service_ready_bypass_support import install_ready_bypass


def patch_successful_backtest(service: LeanBacktestService, monkeypatch: Any) -> None:
    install_ready_bypass(service, monkeypatch)
    install_daily_executor_run_success(monkeypatch)
