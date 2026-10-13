from __future__ import annotations

from kis_mcp_optimize_test_support import run_optimize_with_local_parameter_grid


def test_run_optimize_persists_pending_job_progress(monkeypatch, tmp_path) -> None:
    store, response, _ = run_optimize_with_local_parameter_grid(monkeypatch, tmp_path)

    job = store.get(response["data"]["job_id"])

    assert job is not None
    assert job.status == "pending"
    assert job.result == {"progress": {"done": 0, "total": 4}}
