from __future__ import annotations

from pathlib import Path

from lean_app_build_service_env_support import build_service_with_runtime_env


def test_build_service_reads_runtime_env(monkeypatch, tmp_path: Path) -> None:
    service = build_service_with_runtime_env(monkeypatch, tmp_path)

    assert service.data_root == tmp_path / "data"
    assert service.workspace_root == tmp_path / "workspace"
    assert service.timeout_seconds == 456
    assert service.image_pull_timeout_seconds == 789
    assert service.max_concurrent_runs == 3
    assert service.gateway.base_url == "http://example-gateway:2997"
    assert service.gateway.timeout == 33.0
