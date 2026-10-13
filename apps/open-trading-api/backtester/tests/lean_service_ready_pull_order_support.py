from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_ready_job_support import create_ready_job
from lean_service_ready_service_support import build_ready_service


async def ensure_ready_and_capture_pull_calls(
    monkeypatch: Any, tmp_path: Path
) -> list[tuple[str, int | None]]:
    service = build_ready_service(tmp_path, image_pull_timeout_seconds=321)
    await create_ready_job(service, job_id="job-ready")

    calls: list[tuple[str, int | None]] = []
    monkeypatch.setattr(
        "lean_backend.service.LeanExecutor.check_docker",
        lambda: calls.append(("docker", None)) or True,
    )
    monkeypatch.setattr(
        "lean_backend.service.LeanExecutor.check_image",
        lambda: calls.append(("image", None)) or False,
    )
    monkeypatch.setattr(
        "lean_backend.service.LeanExecutor.pull_image",
        lambda timeout: calls.append(("pull", timeout)) or True,
    )

    await service._ensure_lean_ready("job-ready")
    return calls
