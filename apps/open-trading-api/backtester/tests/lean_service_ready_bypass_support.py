from __future__ import annotations

from typing import Any

from lean_backend.service import LeanBacktestService


def install_ready_bypass(service: LeanBacktestService, monkeypatch: Any) -> None:
    async def noop_ensure(*args, **kwargs):
        return None

    monkeypatch.setattr(service, "_ensure_lean_ready", noop_ensure)
