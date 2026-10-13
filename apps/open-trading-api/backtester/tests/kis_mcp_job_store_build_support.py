from __future__ import annotations

from pathlib import Path

from kis_mcp.tools import backtest


def build_temp_job_store(monkeypatch, job_dir: Path) -> backtest.JobStore:
    monkeypatch.setattr(backtest, "_JOB_STORE_DIR", job_dir)
    return backtest.JobStore()
