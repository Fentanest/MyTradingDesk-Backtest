from __future__ import annotations

from pathlib import Path

from job_store_builder_support import build_persisted_job_store


async def reload_interrupted_job(tmp_path: Path):
    store = build_persisted_job_store(tmp_path)
    await store.create(
        job_id="job-running",
        strategy_name="momentum",
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-01-31",
        interval="1d",
    )
    await store.update("job-running", state="running", progress=55, append_log="pulling image")

    reloaded = build_persisted_job_store(tmp_path)
    return await reloaded.get("job-running")
