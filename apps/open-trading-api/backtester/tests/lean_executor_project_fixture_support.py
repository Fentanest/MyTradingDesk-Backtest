from __future__ import annotations

from pathlib import Path

from kis_backtest.lean.project_manager import LeanProject


def build_translated_mount_project_fixture(
    tmp_path: Path,
) -> tuple[LeanProject, Path, Path, Path]:
    container_root = tmp_path / "container-root"
    host_root = tmp_path / "host-root"
    project_dir = container_root / "workspace" / "lean" / "jobs" / "job-1" / "projects" / "job-1"
    data_dir = container_root / "workspace" / "lean" / "jobs" / "job-1" / "data"
    results_dir = project_dir / "backtests"

    (data_dir / "symbol-properties").mkdir(parents=True, exist_ok=True)
    project_dir.mkdir(parents=True, exist_ok=True)
    results_dir.mkdir(parents=True, exist_ok=True)
    host_root.mkdir(parents=True, exist_ok=True)

    (data_dir / "symbol-properties" / "symbol-properties-database.csv").write_text("ticker,market\n")

    project = LeanProject(
        run_id="job-1",
        project_dir=project_dir,
        data_dir=data_dir,
        symbols=["005930"],
        start_date="2026-01-01",
        end_date="2026-01-31",
        initial_capital=1000000,
    )

    return project, results_dir, container_root, host_root
