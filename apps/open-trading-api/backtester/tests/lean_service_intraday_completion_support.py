from __future__ import annotations

from lean_backend.service import LeanBacktestService

from lean_service_intraday_run_patch_support import (
    install_intraday_executor_run_success,
)
from lean_service_ready_bypass_support import install_ready_bypass


def patch_intraday_backtest_success(service: LeanBacktestService, monkeypatch: Any) -> None:
    install_ready_bypass(service, monkeypatch)
    install_intraday_executor_run_success(monkeypatch)
