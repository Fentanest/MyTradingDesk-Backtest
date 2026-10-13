from __future__ import annotations

from lean_app_result_fetch_support import fetch_failed_result_response


def test_lean_app_result_returns_failed_payload_for_failed_job() -> None:
    result = fetch_failed_result_response()

    assert result.status_code == 200
    assert result.json() == {
        "success": False,
        "job_id": None,
        "status": None,
        "data": None,
        "message": "lean failed",
    }
