from __future__ import annotations

import pytest

from job_store_state_test_support import create_and_update_sample_job


@pytest.mark.asyncio
async def test_job_store_create_and_update_progress() -> None:
    created_state, item = await create_and_update_sample_job()
    assert created_state == "queued"

    assert item is not None
    assert item.progress == 35
    assert item.logs == ["fetching candles"]
