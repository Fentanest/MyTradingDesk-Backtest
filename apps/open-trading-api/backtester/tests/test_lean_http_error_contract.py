import json
from pathlib import Path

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
    ("COST_INPUT_INVALID: 미장 매도에는 거래세가 없습니다(tax_rate)", "COST_INPUT_INVALID", "비용 입력값이 올바르지 않습니다. 증권사, 수수료, 매도세와 슬리피지를 확인해 주세요."),
])
def test_lean_preflight_response_matches_rust_guidance(tmp_path, caplog, reason, code, message):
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
    assert response.json()["code"] == "invalid_request"
    assert response.json()["details"]["reason"] == reason
    assert reason in caplog.text
    assert response.json()["details"]["error_code"] == code
    assert response.json()["message"] == message


INVENTORY = json.loads((Path(__file__).parent / "fixtures/backtest_user_error_inventory.json").read_text(encoding="utf-8"))["rows"]


@pytest.mark.parametrize("row", INVENTORY, ids=[row["id"] for row in INVENTORY])
def test_user_error_inventory_row(row, tmp_path):
    """Every row of the error-source inventory; Rust backtest_api::response_tests reads the same rows."""
    from lean_backend.http_errors import user_error, with_code

    if row["path"] == "request":  # LEAN request validators: the real 422 handler
        from lean_backend.app import create_app

        class Unused:
            workspace_root = tmp_path
            data_root = tmp_path

        body = {"symbols": ["005930"], "start_date": "2026-01-02", "end_date": "2026-03-31",
                "initial_capital": 10000, "yaml_content": "unused"} | row["request"]
        response = TestClient(create_app(Unused())).post("/api/backtest/run", json=body)
        assert (response.status_code, response.json()["code"], response.json()["message"]) == (422, "validation_error", row["message"])
        assert isinstance(response.json()["details"], list)
        return
    reason = with_code(row["wrap"], row["reason"]) if "wrap" in row else row["reason"]
    path = "preflight" if row["path"] == "http" else row["path"]  # http literals must already be user sentences
    assert user_error(reason, path) == (row["error_code"], row["message"])


@pytest.mark.asyncio
async def test_instrument_refusal_keeps_its_own_code(tmp_path):
    """결함 2: load_krx_instruments 의 KRX_TICK_* 는 시장 미지원으로 감싸지지 않는다."""
    from lean_backend.http_errors import user_error
    from lean_backend.schemas import BacktestRunRequest
    from lean_backend.service import LeanBacktestError
    from lean_service_backtest_harness_support import build_backtest_service

    document = (Path(__file__).resolve().parents[4] / "contracts/strategy/fixtures/F01-basic-roundtrip.kis.yaml").read_text()
    service = build_backtest_service(tmp_path)
    request = BacktestRunRequest(yaml_content=document, symbols=["999999"], start_date="2026-07-01",
                                 end_date="2026-07-02", broker="kiwoom")
    with pytest.raises(LeanBacktestError) as error:
        await service.submit(request)
    assert user_error(str(error.value), error.value.path)[0] == "KRX_TICK_METADATA_UNAVAILABLE"


def test_lean_400_contract_fixture(tmp_path, caplog):
    import json
    from pathlib import Path

    from lean_backend.app import create_app
    from lean_backend.service import LeanBacktestError

    fixture = next(item for item in json.loads((Path(__file__).resolve().parents[2] / "contracts/http-error-contract.json").read_text())["fixtures"]
                   if item["service"] == "lean-backtester" and item["status"] == 400)

    class RejectedService:
        workspace_root = tmp_path
        data_root = tmp_path

        async def submit(self, request):
            raise LeanBacktestError(fixture["legacy"]["detail"])

    response = TestClient(create_app(RejectedService())).post("/api/backtest/run", json={
        "symbols": ["005930"], "start_date": "2026-01-02", "end_date": "2026-03-31",
        "initial_capital": 10000, "yaml_content": "unused",
    })
    assert response.status_code == fixture["status"]
    assert response.json() == fixture["expected"]
    assert fixture["legacy"]["detail"] in caplog.text


@pytest.mark.asyncio
async def test_failed_jobs_use_execution_failure_guidance_and_log_reason(tmp_path, caplog):
    from lean_backend.jobs import JobStore
    from lean_backend.schemas import BacktestRunRequest
    from lean_backend.service import LeanBacktestService

    class FailingService(LeanBacktestService):
        async def _perform_backtest(self, job_id, request):
            raise RuntimeError("serde failure: 골든크로스 at /private/strategy.yaml")

    jobs = JobStore(tmp_path / "jobs")
    service = FailingService(gateway=None, jobs=jobs, workspace_root=tmp_path / "workspace", data_root=tmp_path)
    request = BacktestRunRequest(symbols=["005930"], start_date="2026-01-02", end_date="2026-03-31", initial_capital=10000, yaml_content="unused")
    await jobs.create(job_id="failed", strategy_name="test", symbols=request.symbols, start_date=request.start_date, end_date=request.end_date, interval="1d")
    await service._run_job("failed", request)
    status = await service.get_status("failed")
    rows = await service.get_jobs()
    assert status["error"] == rows[0]["error"]
    assert status["error"].startswith("백테스트 실행 중 오류가 발생했습니다.")
    assert "serde" not in status["error"] and "/private" not in status["error"]
    assert "serde failure: 골든크로스 at /private/strategy.yaml" in caplog.text
    assert (await jobs.get("failed")).error == "serde failure: 골든크로스 at /private/strategy.yaml"

    # 결함 1: 실행 중 원인별 한국어 안내(종목 앞머리 포함)는 작업 상태·목록에서 덮이지 않는다.
    guidance = "005930: 국내 주식 일봉을 불러오지 못했습니다. 캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요."
    await jobs.create(job_id="gap", strategy_name="test", symbols=request.symbols, start_date=request.start_date, end_date=request.end_date, interval="1d")
    await jobs.update("gap", state="failed", error=guidance)
    assert (await service.get_status("gap"))["error"] == guidance
    assert (await service.get_status("gap"))["error_code"] is None


def test_unreadable_collection_master_guidance_and_unreachable_lean_auth(caplog):
    from datetime import date

    from lean_backend.historical_store import CandleStoreRangeError
    from lean_backend.service import candle_store_guidance

    error = CandleStoreRangeError(asset="equity_kr", market="krx", symbol="005930", timeframe="D",
                                  start_date=date(2026, 1, 2), end_date=date(2026, 3, 31), not_collected="수집 대상 확인 불가")
    message = candle_store_guidance(error, "005930", "국내 주식 일봉")
    assert "수집 대상에서 목록을 다시 확인" in message
    assert "종목 마스터 읽기 상태와 저장 경로 권한" in message
    assert "시스템 현황" not in message
    assert "수집 대상 확인 불가" in caplog.text
    assert error_payload(403)["message"] == "요청 권한이 없어 처리할 수 없습니다."
