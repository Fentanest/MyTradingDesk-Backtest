from __future__ import annotations

from pathlib import Path

from lean_executor_mount_test_support import run_executor_with_translated_mounts


def test_run_mounts_translated_lean_config_path(monkeypatch, tmp_path: Path) -> None:
    cmd, host_root = run_executor_with_translated_mounts(monkeypatch, tmp_path)

    expected_config = str((host_root / "workspace" / "lean" / "jobs" / "job-1" / "projects" / "job-1" / "lean-config.json").resolve())

    assert f"{expected_config}:/Lean/Launcher/bin/Debug/config.json:ro" in cmd
