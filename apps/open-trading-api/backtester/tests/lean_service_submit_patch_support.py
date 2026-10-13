from __future__ import annotations

import asyncio
from typing import Any

from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestService


def patch_submit_success(service: LeanBacktestService, monkeypatch: Any) -> None:
    async def fake_perform(job_id: str, request: BacktestRunRequest) -> dict[str, object]:
        await asyncio.sleep(0)
        return {"run_id": job_id, "strategy_name": "sma", "equity_curve": {}, "interval": request.interval}

    monkeypatch.setattr(service, "_perform_backtest", fake_perform)
