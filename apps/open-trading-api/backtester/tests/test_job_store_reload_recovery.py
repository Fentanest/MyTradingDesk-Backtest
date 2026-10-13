from __future__ import annotations

from pathlib import Path

import pytest

from job_store_persistence_test_support import reload_interrupted_job


@pytest.mark.asyncio
async def test_job_store_marks_incomplete_jobs_interrupted_on_reload(tmp_path: Path) -> None:
    item = await reload_interrupted_job(tmp_path)

    assert item is not None
    assert item.state == "failed"
    assert item.progress == 100
    assert item.error == "service restarted before the job finished"
    assert item.logs[-1] == "job interrupted: service restarted before completion"
