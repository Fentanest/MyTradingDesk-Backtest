import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from lean_backend.http_errors import error_payload, install_error_handlers


@pytest.mark.parametrize(
    ("status", "code"),
    [
        (400, "invalid_request"),
        (404, "not_found"),
        (409, "conflict"),
        (422, "validation_error"),
        (500, "internal_error"),
    ],
)
def test_lean_error_fixture_mapping(status: int, code: str) -> None:
    payload = error_payload(status, {"message": "fixture message"})
    assert payload == {
        "code": code,
        "message": "fixture message",
        "details": {"message": "fixture message"},
    }


def test_lean_unhandled_exception_uses_nonempty_standard_envelope() -> None:
    app = FastAPI()
    install_error_handlers(app)

    @app.get("/failure")
    def failure() -> None:
        raise RuntimeError("private failure")

    response = TestClient(app, raise_server_exceptions=False).get("/failure")
    assert response.status_code == 500
    assert response.json()["code"] == "internal_error"
    assert response.json()["message"] == "서버 오류로 요청을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요."


@pytest.mark.parametrize(("reason", "code", "message"), [
    ("COST_INPUT_INVALID: broker=unknown", "COST_INPUT_INVALID", "비용 입력값이 올바르지 않습니다. 증권사, 수수료, 매도세와 슬리피지를 확인해 주세요."),
    ("COST_INPUT_INVALID: 미장 매도에는 거래세가 없습니다(tax_rate)", "COST_INPUT_INVALID", "미장 매도에는 거래세가 없습니다(tax_rate)"),
])
def test_lean_preflight_response_matches_rust_guidance(tmp_path, reason, code, message):
    from lean_backend.app import create_app
    from lean_backend.service import LeanBacktestError

    class RejectedService:
        workspace_root = tmp_path
        data_root = tmp_path

        async def submit(self, request):
            raise LeanBacktestError(reason)

    response = TestClient(create_app(RejectedService())).post("/api/backtest/run", json={
        "symbols": ["005930"], "start_date": "2026-01-02", "end_date": "2026-03-31",
        "initial_capital": 10000, "yaml_content": "unused"
    })
    assert response.status_code == 400
    assert response.json()["code"] == code
    assert response.json()["details"]["error_code"] == code
    assert response.json()["message"] == message
