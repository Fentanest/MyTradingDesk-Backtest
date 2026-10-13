from __future__ import annotations

from types import SimpleNamespace

from kis_mcp_optimize_call_support import run_sample_optimize
from kis_mcp.tools import backtest


def run_optimize_and_capture_schedule(monkeypatch):
    scheduled = []

    def fake_create_task(coro):
        scheduled.append(coro)
        coro.close()
        return SimpleNamespace()

    monkeypatch.setattr(backtest.asyncio, "create_task", fake_create_task)

    response = run_sample_optimize()

    return response, scheduled
