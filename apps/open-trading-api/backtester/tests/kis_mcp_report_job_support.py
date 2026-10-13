from __future__ import annotations

from kis_mcp.tools import backtest

from kis_mcp_report_result_support import build_completed_report_result
from kis_mcp_test_support import use_temp_job_store


def seed_completed_report_job(monkeypatch, tmp_path) -> None:
    store = use_temp_job_store(monkeypatch, tmp_path)

    job = backtest.BacktestJob(
        job_id="job-1",
        status="completed",
        strategy_name="sma_crossover",
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-12-31",
    )
    job.result = build_completed_report_result()
    store.save(job)
