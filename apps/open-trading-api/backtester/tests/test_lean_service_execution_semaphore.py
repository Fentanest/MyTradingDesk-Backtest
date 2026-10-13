from __future__ import annotations

import asyncio
import threading
import time

import pytest

from kis_backtest.lean.executor import LeanExecutor
from lean_service_service_builder_support import build_test_service


@pytest.mark.asyncio
async def test_lean_execution_semaphore_bounds_concurrent_containers(tmp_path, monkeypatch) -> None:
    service = build_test_service(
        tmp_path,
        gateway=object(),
        max_concurrent_runs=2,
    )
    for job_id in ("job-1", "job-2", "job-3", "job-4"):
        await service.jobs.create(
            job_id=job_id,
            strategy_name="test",
            symbols=["005930"],
            start_date="2026-01-01",
            end_date="2026-01-31",
            interval="1d",
        )

    active = 0
    peak = 0
    lock = threading.Lock()

    def fake_run(project, stream_logs, timeout):
        nonlocal active, peak
        with lock:
            active += 1
            peak = max(peak, active)
        time.sleep(0.03)
        with lock:
            active -= 1
        return object()

    monkeypatch.setattr(LeanExecutor, "run", fake_run)
    await asyncio.gather(
        *(service._execute_lean_with_limit(job_id, object()) for job_id in ("job-1", "job-2", "job-3", "job-4"))
    )

    assert peak == 2
