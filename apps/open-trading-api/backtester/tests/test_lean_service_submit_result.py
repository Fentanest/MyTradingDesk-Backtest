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
async def test_service_submit_persists_completed_result_for_lookup(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    service = build_submit_service(tmp_path)
    patch_submit_success(service, monkeypatch)

    job_id = await submit_and_wait_for_completion(service, build_submit_request())

    assert (await service.get_result(job_id))["run_id"] == job_id
