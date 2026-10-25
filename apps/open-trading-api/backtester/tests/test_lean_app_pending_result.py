from __future__ import annotations

from lean_app_result_fetch_support import fetch_pending_result_response


def test_lean_app_result_returns_conflict_for_running_job() -> None:
    result = fetch_pending_result_response()

    assert result.status_code == 409
    assert result.json()["details"] == "백테스트가 아직 완료되지 않았습니다. 완료 후 다시 확인해 주세요."
