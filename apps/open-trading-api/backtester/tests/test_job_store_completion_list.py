from __future__ import annotations

from pathlib import Path

import pytest

from job_store_builder_support import build_persisted_job_store
from job_store_state_test_support import complete_sample_job_and_list


@pytest.mark.asyncio
async def test_job_store_completion_snapshot_and_list() -> None:
    snapshot, items = await complete_sample_job_and_list()

    assert snapshot["state"] == "completed"
    assert snapshot["result_available"] is True
    assert len(items) == 1
    assert items[0]["job_id"] == "job-1"
    assert items[0]["data_warnings_count"] == 0
    assert items[0]["membership_ledger_unavailable"] is False


@pytest.mark.asyncio
async def test_job_store_list_summarizes_warnings_from_a_reloaded_result(tmp_path: Path) -> None:
    store = build_persisted_job_store(tmp_path)
    await store.create(
        job_id="job-warnings",
        strategy_name="momentum",
        symbols=["AAPL"],
        start_date="2024-01-01",
        end_date="2024-06-30",
        interval="1d",
    )
    await store.update(
        "job-warnings",
        state="completed",
        progress=100,
        result={
            "data_warnings": ["구성 이력 읽기 실패", "가격 급변"],
            "membership_evidence": [None, {"status": "ledger_unavailable"}],
        },
    )

    [job] = await build_persisted_job_store(tmp_path).list()
    assert job["state"] == "completed"
    assert job["result_available"] is True
    assert job["data_warnings_count"] == 2
    assert job["membership_ledger_unavailable"] is True
