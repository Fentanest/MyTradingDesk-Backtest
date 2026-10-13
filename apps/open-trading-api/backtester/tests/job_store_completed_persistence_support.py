from __future__ import annotations

from pathlib import Path

from job_store_builder_support import build_persisted_job_store


async def persist_completed_job_and_reload(tmp_path: Path):
    store = build_persisted_job_store(tmp_path)
    await store.create(
        job_id="job-persist",
        strategy_name="momentum",
        symbols=["AAPL"],
        start_date="2024-01-01",
        end_date="2024-06-30",
        interval="1d",
    )
    await store.update("job-persist", state="completed", progress=100, result={"run_id": "job-persist"})

    reloaded = build_persisted_job_store(tmp_path)
    return await reloaded.get("job-persist")
