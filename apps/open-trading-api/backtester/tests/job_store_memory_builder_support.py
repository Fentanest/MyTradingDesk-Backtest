from __future__ import annotations

from lean_backend.jobs import JobStore


def build_memory_job_store() -> JobStore:
    return JobStore()
