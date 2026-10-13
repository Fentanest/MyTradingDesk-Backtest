from __future__ import annotations

from typing import Any

from kis_backtest.lean.executor import LeanRun
from kis_backtest.lean.project_manager import LeanProject

from lean_service_backtest_intraday_result_support import (
    write_fake_intraday_algorithm_result,
)


def install_intraday_executor_run_success(monkeypatch: Any) -> None:
    def fake_run(project: LeanProject, stream_logs: bool = False, timeout: int = 600) -> LeanRun:
        write_fake_intraday_algorithm_result(project.output_dir)
        return LeanRun(project=project, success=True, output_dir=project.output_dir)

    monkeypatch.setattr("lean_backend.service.LeanExecutor.run", fake_run)
