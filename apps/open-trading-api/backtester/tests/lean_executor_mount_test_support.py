from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_executor_mount_path_support import prepare_translated_mount_project
from lean_executor_run_call_support import run_executor
from lean_executor_run_patch_support import install_successful_run_capture


def run_executor_with_translated_mounts(monkeypatch: Any, tmp_path: Path) -> tuple[list[str], Path]:
    project, results_dir, host_root = prepare_translated_mount_project(monkeypatch, tmp_path)
    captured = install_successful_run_capture(monkeypatch, results_dir)

    run_executor(project, timeout=30)
    return captured["cmd"], host_root
