from __future__ import annotations

import pytest

from job_store_state_test_support import complete_sample_job_and_list


@pytest.mark.asyncio
async def test_job_store_completion_snapshot_and_list() -> None:
    snapshot, items = await complete_sample_job_and_list()

    assert snapshot["state"] == "completed"
    assert snapshot["result_available"] is True
    assert len(items) == 1
    assert items[0]["job_id"] == "job-1"
