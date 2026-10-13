from __future__ import annotations

import asyncio

from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestService


async def submit_and_wait_for_completion(service: LeanBacktestService, request: BacktestRunRequest) -> str:
    job_id = await service.submit(request)
    for _ in range(20):
        status = await service.get_status(job_id)
        if status and status["state"] == "completed":
            break
        await asyncio.sleep(0.01)
    return job_id
