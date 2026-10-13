from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_ready_job_support import create_ready_job
from lean_service_ready_service_support import build_ready_service


async def ensure_ready_and_fetch_status(
    monkeypatch: Any, tmp_path: Path
) -> dict[str, Any] | None:
    service = build_ready_service(tmp_path, image_pull_timeout_seconds=321)
    await create_ready_job(service, job_id="job-ready")

    monkeypatch.setattr("lean_backend.service.LeanExecutor.check_docker", lambda: True)
    monkeypatch.setattr("lean_backend.service.LeanExecutor.check_image", lambda: False)
    monkeypatch.setattr("lean_backend.service.LeanExecutor.pull_image", lambda timeout: True)

    await service._ensure_lean_ready("job-ready")
    return await service.get_status("job-ready")
