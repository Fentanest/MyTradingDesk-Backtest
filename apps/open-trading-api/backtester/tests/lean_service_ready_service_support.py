from __future__ import annotations

from pathlib import Path

from lean_service_service_builder_support import build_test_service


def build_ready_service(
    tmp_path: Path, *, image_pull_timeout_seconds: int = 120
):
    return build_test_service(
        gateway=object(),
        tmp_path=tmp_path,
        timeout_seconds=120,
        image_pull_timeout_seconds=image_pull_timeout_seconds,
    )
