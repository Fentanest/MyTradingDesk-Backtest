from __future__ import annotations

from job_store_builder_support import build_memory_job_store


async def create_and_update_sample_job() -> tuple[str, object | None]:
    store = build_memory_job_store()
    created = await store.create(
        job_id="job-1",
        strategy_name="sma_crossover",
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-03-31",
        interval="1d",
    )
    created_state = created.state
    await store.update("job-1", state="running", progress=35, append_log="fetching candles")
    item = await store.get("job-1")
    return created_state, item
