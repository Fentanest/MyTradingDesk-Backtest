from __future__ import annotations

from job_store_builder_support import build_memory_job_store
from job_store_test_support import create_sample_job


async def complete_sample_job_and_list() -> tuple[dict[str, object], list[dict[str, object]]]:
    store = build_memory_job_store()
    await create_sample_job(store)
    await store.update("job-1", state="completed", progress=100, result={"run_id": "job-1"})
    snapshot = (await store.get("job-1")).snapshot()  # type: ignore[union-attr]
    items = await store.list()
    return snapshot, items
