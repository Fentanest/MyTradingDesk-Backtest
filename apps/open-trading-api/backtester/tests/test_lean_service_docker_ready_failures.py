from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_ready_call_support import ensure_ready_without_docker


@pytest.mark.asyncio
async def test_ensure_lean_ready_fails_without_docker(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    with pytest.raises(Exception, match="백테스트 실행 환경에 연결하지 못했습니다"):
        await ensure_ready_without_docker(monkeypatch, tmp_path)
