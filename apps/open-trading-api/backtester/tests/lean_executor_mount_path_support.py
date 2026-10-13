from __future__ import annotations

from pathlib import Path
from typing import Any

from kis_backtest.lean.project_manager import LeanProject
from lean_executor_project_fixture_support import build_translated_mount_project_fixture
from lean_executor_self_mount_support import install_self_mounts


def prepare_translated_mount_project(monkeypatch: Any, tmp_path: Path) -> tuple[LeanProject, Path, Path]:
    project, results_dir, container_root, host_root = build_translated_mount_project_fixture(tmp_path)
    install_self_mounts(monkeypatch, container_root, host_root)
    return project, results_dir, host_root
