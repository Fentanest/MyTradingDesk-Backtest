from __future__ import annotations

from lean_app_route_fetch_support import fetch_job_route_responses


def test_lean_app_job_routes_expose_status_result_and_delete() -> None:
    status, result, deleted = fetch_job_route_responses()

    assert status.status_code == 200
    assert status.json()["data"]["state"] == "completed"
    assert result.status_code == 200
    assert result.json()["data"]["run_id"] == "job-123"
    assert deleted.status_code == 200
    assert deleted.json()["job_id"] == "job-123"
