from __future__ import annotations

from pathlib import Path

from lean_backend.jobs import JobStore


def build_persisted_job_store(tmp_path: Path) -> JobStore:
    return JobStore(tmp_path)
