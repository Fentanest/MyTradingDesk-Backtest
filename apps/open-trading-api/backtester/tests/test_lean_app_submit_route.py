from __future__ import annotations

from lean_app_route_fetch_support import submit_backtest_run_response


def test_lean_app_submit_route_returns_running_job() -> None:
    run_response = submit_backtest_run_response()

    assert run_response.status_code == 200
    assert run_response.json() == {
        "success": True,
        "job_id": "job-123",
        "status": "running",
        "data": None,
        "message": None,
    }
