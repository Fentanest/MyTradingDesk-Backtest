from __future__ import annotations

from pathlib import Path
from typing import Any

from kis_backtest.lean.executor import LeanExecutor
from lean_executor_self_mount_support import install_self_mounts


def translate_host_path_with_self_mounts(monkeypatch: Any, tmp_path: Path) -> tuple[Path, Path]:
    container_root = tmp_path / "container-root"
    host_root = tmp_path / "host-root"
    container_root.mkdir()
    host_root.mkdir()

    install_self_mounts(monkeypatch, container_root, host_root)

    translated = LeanExecutor._host_path(container_root / "workspace" / "lean" / "jobs")
    return translated, host_root
