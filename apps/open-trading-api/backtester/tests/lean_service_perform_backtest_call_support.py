from __future__ import annotations

from typing import Any

from lean_backend.service import LeanBacktestService


async def perform_backtest(service: LeanBacktestService, job_id: str, request: Any) -> dict[str, Any]:
    return await service._perform_backtest(job_id, request)
