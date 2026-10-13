from __future__ import annotations

from pathlib import Path


def build_temp_job_store_dir(tmp_path: Path) -> Path:
    return tmp_path / "jobs"
