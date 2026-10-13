from __future__ import annotations

from lean_app_result_fetch_support import fetch_missing_job_route_responses


def test_lean_app_missing_job_returns_404() -> None:
    status, result, deleted = fetch_missing_job_route_responses()

    assert status.status_code == 404
    assert result.status_code == 404
    assert deleted.status_code == 404
