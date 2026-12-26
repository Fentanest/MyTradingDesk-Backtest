"""Shared helpers for explicit offline LEAN E2E probes and run patches."""

from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any, Callable

_LEAN_SUPPORT_FILES = (
    "symbol-properties/symbol-properties-database.csv",
    "market-hours/market-hours-database.json",
)


def copy_lean_support(data_dir: Path, image_id: str) -> None:
    """Copy offline LEAN instrument/market-hours support files from the image."""
    for relative in _LEAN_SUPPORT_FILES:
        copied = subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--network",
                "none",
                "--read-only",
                "--cpus",
                "1",
                "--memory",
                "128m",
                "--pids-limit",
                "32",
                "--entrypoint",
                "/bin/cat",
                image_id,
                "/Lean/Data/" + relative,
            ],
            capture_output=True,
            timeout=30,
            check=True,
        )
        target = data_dir / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(copied.stdout)


def cleanup_lean_output(image_id: str, tmp_path: Path) -> None:
    """Remove the root-owned files LEAN writes into the bind-mounted results dir."""
    if not (tmp_path / "svc").exists():
        return
    subprocess.run(
        [
            "docker",
            "run",
            "--rm",
            "--network",
            "none",
            "--read-only",
            "-v",
            f"{tmp_path}:/cleanup",
            "--entrypoint",
            "/bin/sh",
            image_id,
            "-c",
            "rm -rf /cleanup/svc",
        ],
        capture_output=True,
        timeout=30,
        check=True,
    )


def install_executor_run_success(
    monkeypatch: Any, write_result: Callable[[Path], None]
) -> None:
    """Patch LeanExecutor.run to write a fake algorithm result and succeed."""
    from kis_backtest.lean.executor import LeanRun
    from kis_backtest.lean.project_manager import LeanProject

    def fake_run(
        project: LeanProject, stream_logs: bool = False, timeout: int = 600
    ) -> LeanRun:
        write_result(project.output_dir)
        return LeanRun(project=project, success=True, output_dir=project.output_dir)

    monkeypatch.setattr("lean_backend.service.LeanExecutor.run", fake_run)
