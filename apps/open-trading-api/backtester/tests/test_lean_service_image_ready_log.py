from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_ready_call_support import ensure_ready_and_fetch_status


@pytest.mark.asyncio
async def test_ensure_lean_ready_appends_ready_log(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    status = await ensure_ready_and_fetch_status(monkeypatch, tmp_path)

    assert status is not None
    assert "quantconnect/lean image ready" in status["logs"]
