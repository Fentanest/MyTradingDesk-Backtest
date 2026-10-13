from __future__ import annotations

from pathlib import Path

from kis_mcp.tools import backtest

from kis_mcp_job_store_build_support import build_temp_job_store
from kis_mcp_job_store_dir_support import build_temp_job_store_dir
from kis_mcp_job_store_patch_support import install_temp_job_store

def use_temp_job_store(monkeypatch, tmp_path: Path) -> backtest.JobStore:
    job_dir = build_temp_job_store_dir(tmp_path)
    store = build_temp_job_store(monkeypatch, job_dir)
    return install_temp_job_store(monkeypatch, store)
