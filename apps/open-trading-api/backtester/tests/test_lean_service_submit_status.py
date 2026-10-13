from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_submit_completion_support import (
    patch_submit_success,
    submit_and_wait_for_completion,
)
from lean_service_submit_request_support import build_submit_request
from lean_service_submit_test_support import (
    build_submit_service,
)


@pytest.mark.asyncio
async def test_service_submit_transitions_job_to_completed_state(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    service = build_submit_service(tmp_path)
    patch_submit_success(service, monkeypatch)

    job_id = await submit_and_wait_for_completion(service, build_submit_request())

    final = await service.get_status(job_id)
    assert final is not None
    assert final["state"] == "completed"
