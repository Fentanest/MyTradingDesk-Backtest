from __future__ import annotations

from typing import Any

from lean_backend.service import LeanBacktestService

from lean_service_benchmark_job_support import prepare_benchmark_failure_job
from lean_service_benchmark_run_support import run_benchmark_failure_backtest


async def perform_benchmark_failure_backtest(
    service: LeanBacktestService, monkeypatch: Any, job_id: str = "job-benchmark-skip"
) -> tuple[dict[str, Any], dict[str, Any] | None]:
    request = await prepare_benchmark_failure_job(service, job_id=job_id)
    return await run_benchmark_failure_backtest(service, monkeypatch, job_id=job_id, request=request)
