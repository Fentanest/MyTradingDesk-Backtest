from __future__ import annotations

from lean_backend.service import LeanBacktestService


async def create_ready_job(service: LeanBacktestService, *, job_id: str) -> None:
    await service.jobs.create(
        job_id=job_id,
        strategy_name="sma",
        symbols=["005930"],
        start_date="2024-05-01",
        end_date="2024-05-03",
        interval="1d",
    )
