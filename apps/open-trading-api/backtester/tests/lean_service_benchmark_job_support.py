from __future__ import annotations

from lean_backend.service import LeanBacktestService

from lean_service_domestic_request_support import build_domestic_daily_request


async def prepare_benchmark_failure_job(
    service: LeanBacktestService, job_id: str = "job-benchmark-skip"
):
    request = build_domestic_daily_request()
    await service.jobs.create(
        job_id=job_id,
        strategy_name="sma",
        symbols=request.symbols,
        start_date=request.start_date,
        end_date=request.end_date,
        interval=request.interval,
    )
    return request
