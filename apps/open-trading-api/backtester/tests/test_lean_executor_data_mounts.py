from __future__ import annotations

from pathlib import Path

from lean_executor_mount_test_support import run_executor_with_translated_mounts


def test_run_mounts_project_data_and_results_from_translated_host_paths(monkeypatch, tmp_path: Path) -> None:
    cmd, host_root = run_executor_with_translated_mounts(monkeypatch, tmp_path)

    expected_project = str((host_root / "workspace" / "lean" / "jobs" / "job-1" / "projects" / "job-1").resolve())
    expected_data = str((host_root / "workspace" / "lean" / "jobs" / "job-1" / "data").resolve())
    expected_results = str((host_root / "workspace" / "lean" / "jobs" / "job-1" / "projects" / "job-1" / "backtests").resolve())

    assert f"{expected_project}:/Algorithm:ro" in cmd
    assert f"{expected_data}:/Data:ro" in cmd
    assert f"{expected_results}:/Results" in cmd
