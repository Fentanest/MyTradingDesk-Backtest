from __future__ import annotations

from pathlib import Path

import pytest

from job_store_persistence_test_support import persist_completed_job_and_reload


@pytest.mark.asyncio
async def test_job_store_persists_to_disk(tmp_path: Path) -> None:
    item = await persist_completed_job_and_reload(tmp_path)
    assert item is not None
    assert item.state == "completed"
    assert item.result == {"run_id": "job-persist"}
