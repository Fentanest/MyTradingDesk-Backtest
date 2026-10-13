from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_ready_call_support import ensure_ready_and_capture_pull_calls


@pytest.mark.asyncio
async def test_ensure_lean_ready_pulls_image_in_order(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    calls = await ensure_ready_and_capture_pull_calls(monkeypatch, tmp_path)

    assert calls == [("docker", None), ("image", None), ("pull", 321)]
