from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_ready_job_support import create_ready_job
from lean_service_ready_service_support import build_ready_service


async def ensure_ready_without_docker(monkeypatch: Any, tmp_path: Path) -> None:
    service = build_ready_service(tmp_path)
    await create_ready_job(service, job_id="job-no-docker")
    monkeypatch.setattr("lean_backend.service.LeanExecutor.check_docker", lambda: False)
    await service._ensure_lean_ready("job-no-docker")
