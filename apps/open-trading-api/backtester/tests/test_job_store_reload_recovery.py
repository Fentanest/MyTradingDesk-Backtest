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
    assert item.error == "서버가 재시작되어 백테스트가 중단되었습니다. 다시 실행해 주세요."
    assert item.logs[-1] == "서버 재시작으로 작업 중단. 다시 실행해 주세요."
