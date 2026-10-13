from __future__ import annotations

import pytest

from job_store_state_test_support import delete_sample_job_and_lookup


@pytest.mark.asyncio
async def test_job_store_delete_removes_job() -> None:
    deleted, item = await delete_sample_job_and_lookup()

    assert deleted is not None
    assert item is None
