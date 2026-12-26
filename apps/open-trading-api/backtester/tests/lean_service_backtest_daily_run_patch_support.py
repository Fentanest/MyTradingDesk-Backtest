from __future__ import annotations

from typing import Any

from lean_probe_support import install_executor_run_success
from lean_service_backtest_daily_result_support import write_fake_algorithm_result


def install_daily_executor_run_success(monkeypatch: Any) -> None:
    install_executor_run_success(monkeypatch, write_fake_algorithm_result)
