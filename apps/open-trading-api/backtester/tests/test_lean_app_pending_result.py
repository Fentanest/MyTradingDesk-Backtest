from __future__ import annotations

from lean_app_result_fetch_support import fetch_pending_result_response


def test_lean_app_result_returns_conflict_for_running_job() -> None:
    result = fetch_pending_result_response()

    assert result.status_code == 409
    assert result.json()["details"] == "job is not completed yet"
