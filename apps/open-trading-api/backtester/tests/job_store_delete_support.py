from __future__ import annotations

from job_store_builder_support import build_memory_job_store
from job_store_test_support import create_sample_job


async def delete_sample_job_and_lookup() -> tuple[object | None, object | None]:
    store = build_memory_job_store()
    await create_sample_job(store)
    deleted = await store.delete("job-1")
    item = await store.get("job-1")
    return deleted, item
