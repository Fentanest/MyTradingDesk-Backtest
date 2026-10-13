from __future__ import annotations

from kis_backtest.lean.executor import LeanExecutor
from kis_backtest.lean.project_manager import LeanProject


def run_executor(project: LeanProject, *, timeout: int = 30):
    run = LeanExecutor.run(project, timeout=timeout)
    assert run.success is True
    return run
