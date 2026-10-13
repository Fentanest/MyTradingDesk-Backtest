from __future__ import annotations

from lean_backend.jobs import JobStore


async def create_sample_job(store: JobStore, *, job_id: str = "job-1") -> None:
    await store.create(
        job_id=job_id,
        strategy_name="sma_crossover",
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-03-31",
        interval="1d",
    )
