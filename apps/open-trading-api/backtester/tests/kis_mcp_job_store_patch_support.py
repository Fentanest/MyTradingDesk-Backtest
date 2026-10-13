from __future__ import annotations

from kis_mcp.tools import backtest, report


def install_temp_job_store(monkeypatch, store: backtest.JobStore) -> backtest.JobStore:
    monkeypatch.setattr(backtest, "_job_store", store)
    monkeypatch.setattr(report, "_job_store", store)
    return store
