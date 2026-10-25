"""Track 12 FastAPI non-2xx envelope adapter; broker payloads are not owned here."""

from __future__ import annotations

from typing import Any

from fastapi import FastAPI
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from starlette.exceptions import HTTPException as StarletteHTTPException

HTTP_ERROR_CODES = {
    400: "invalid_request",
    401: "unauthorized",
    403: "forbidden",
    404: "not_found",
    405: "method_not_allowed",
    409: "conflict",
    422: "validation_error",
    429: "rate_limited",
    500: "internal_error",
    502: "upstream_error",
    503: "service_unavailable",
    504: "upstream_timeout",
}



PREFLIGHT_MESSAGES = {
    "INDICATOR_UNSUPPORTED": "현재 지원하지 않는 지표입니다. 전략의 지표를 확인해 주세요.",
    "OUTPUT_UNSUPPORTED": "지원하지 않는 지표 출력입니다. 전략의 출력 항목을 확인해 주세요.",
    "LEAN_MARKET_CONTEXT_UNSUPPORTED": "선택한 시장, 거래소 또는 거래 시간대는 이 실행 방식에서 지원하지 않습니다. 실행 방식에서 캔들 재생을 선택해 주세요.",

    "DAILY_MA_PERIOD_EXCEEDED": "일봉 이동평균 기간은 최대 240봉입니다. 기간을 줄여 주세요.",
    "COST_INPUT_INVALID": "비용 입력값이 올바르지 않습니다. 증권사, 수수료, 매도세와 슬리피지를 확인해 주세요.",
    "RISK_POLICY_UNRESOLVED": "위험 관리 설정을 적용할 수 없습니다. 위험 관리 항목과 거래 시간대를 확인해 주세요.",
    "SERIES_TARGET_UNSUPPORTED": "지원하지 않는 비교 대상입니다. 전략의 종목과 비교 지수를 확인해 주세요.",
    "INDICATOR_PARAMETER_INVALID": "지표 설정값이 올바르지 않습니다. 지표의 기간과 입력값을 확인해 주세요.",
    "RISK_LEGACY_KEY_REMOVED": "더 이상 지원하지 않는 위험 관리 항목이 있습니다. 전략의 위험 관리 설정을 갱신해 주세요.",
    "UNKNOWN_EXECUTION_KEY": "지원하지 않는 전략 항목이 있습니다. 전략 파일의 설정 항목을 확인해 주세요.",
    "SCHEMA_VERSION_UNSUPPORTED": "지원하지 않는 전략 파일 버전입니다. 현재 버전으로 전략을 다시 저장해 주세요.",
    "EXECUTION_TYPE_MISMATCH": "전략 설정값의 형식이 올바르지 않습니다. 전략 파일을 확인해 주세요.",
    "PARAM_UNDEFINED": "전략에 정의되지 않은 설정값이 있습니다. 전략 파일을 확인해 주세요.",
    "PARAM_TYPE_MISMATCH": "전략 설정값의 형식이 맞지 않습니다. 입력값을 확인해 주세요.",
    "PARAM_REFERENCE_INVALID": "전략 설정값의 참조가 올바르지 않습니다. 전략 파일을 확인해 주세요.",
    "REFERENCE_UNKNOWN": "전략에서 참조하는 지표나 값을 찾을 수 없습니다. 전략 파일을 확인해 주세요.",
    "REFERENCE_AMBIGUOUS": "전략의 참조 이름이 중복됩니다. 지표와 변수 이름을 확인해 주세요.",
    "RISK_FIELD_INVALID": "위험 관리 입력값이 올바르지 않습니다. 범위와 필수 항목을 확인해 주세요.",
    "SERIES_INPUT_UNAVAILABLE": "비교에 필요한 캔들이 부족합니다. 캔들 관리에서 종목과 기간을 확인해 주세요.",
    "OUTPUT_ALIAS_CONFLICT": "지표 출력 설정이 서로 다릅니다. 전략의 출력 항목을 확인해 주세요.",
    "STATE_SEMANTICS_UNRESOLVED": "지원하지 않는 상태 설정입니다. 전략의 상태 범위와 저장 방식을 확인해 주세요.",
    "HISTORICAL_FORMING_UNSUPPORTED": "진행 중인 캔들은 백테스트에 사용할 수 없습니다. 완성된 캔들로 설정해 주세요.",
    "HISTORICAL_EVENT_UNSUPPORTED": "과거 캔들로 재현할 수 없는 실시간 조건입니다. 전략의 실행 조건을 확인해 주세요.",
    "HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE": "당시 시점의 재무 자료가 없어 실행할 수 없습니다. 전략의 재무 조건을 확인해 주세요.",
    "COST_HISTORY_UNAVAILABLE": "실행 기간의 비용 자료가 없습니다. 기간과 비용 설정을 확인해 주세요.",
    "KRX_TICK_METADATA_UNAVAILABLE": "국내 종목 정보를 확인할 수 없습니다. 수집 대상에서 종목을 확인하고, 계속 실패하면 운영자 런북에 따라 종목 마스터 읽기 상태를 점검해 주세요.",
    "KRX_TICK_DATE_UNSUPPORTED": "지원하지 않는 과거 호가 단위 기간입니다. 시작일을 확인해 주세요."
}


def preflight_error(reason: str) -> tuple[str | None, str]:
    """Match Rust preflight guidance while retaining the diagnostic code."""
    prefix, separator, detail = reason.partition(":")
    code = prefix if separator and prefix and all(c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_" for c in prefix) else None
    detail = detail.lstrip() if code else reason
    if code in PREFLIGHT_MESSAGES:
        return code, PREFLIGHT_MESSAGES[code]
    if detail and "가" <= detail[0] <= "힣":
        return code, detail
    return code, "실행 조건을 적용할 수 없습니다. 전략, 비용과 검증 설정을 확인해 주세요."


def job_error(reason: str) -> tuple[str | None, str]:
    code, message = preflight_error(reason)
    if code in PREFLIGHT_MESSAGES:
        return code, "백테스트 실행 중 실패했습니다. " + message
    return code, "백테스트 실행 중 오류가 발생했습니다. 실행 조건을 확인한 뒤 다시 실행해 주세요. 계속 실패하면 운영자 런북에 따라 실행 환경과 최근 오류를 점검해 주세요."


def error_code(status: int) -> str:
    return HTTP_ERROR_CODES.get(status, "http_error")


def _message_from_details(details: Any, status: int) -> str:
    if isinstance(details, str) and details.strip():
        return details.strip()
    if isinstance(details, dict):
        for key in ("message", "detail", "error"):
            value = details.get(key)
            if isinstance(value, str) and value.strip():
                return value.strip()
    if status == 422:
        return "입력한 실행 조건이 올바르지 않습니다. 종목, 기간과 전략을 확인해 주세요."
    return {
        400: "요청 내용이 올바르지 않습니다. 입력값을 확인해 주세요.",
        401: "인증이 필요합니다. 로그인 상태를 확인해 주세요.",
        403: "요청 권한이 없어 처리할 수 없습니다.",
        404: "요청한 항목을 찾을 수 없습니다. 목록을 새로고침해 주세요.",
        409: "현재 상태에서는 처리할 수 없습니다. 작업 상태를 확인해 주세요.",
        429: "요청이 많아 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.",
    }.get(status, "요청을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")


def error_payload(
    status: int,
    details: Any = None,
    *,
    message: str | None = None,
    code: str | None = None,
) -> dict[str, Any]:
    return {
        "code": code or error_code(status),
        "message": message or _message_from_details(details, status),
        "details": details,
    }


def error_response(
    status: int,
    details: Any = None,
    *,
    message: str | None = None,
    code: str | None = None,
) -> JSONResponse:
    return JSONResponse(
        status_code=status,
        content=error_payload(status, details, message=message, code=code),
    )


def install_error_handlers(app: FastAPI) -> None:
    @app.exception_handler(RequestValidationError)
    async def validation_error_handler(_, exc: RequestValidationError) -> JSONResponse:
        return error_response(422, exc.errors())

    @app.exception_handler(StarletteHTTPException)
    async def http_error_handler(_, exc: StarletteHTTPException) -> JSONResponse:
        return error_response(exc.status_code, exc.detail)

    @app.exception_handler(Exception)
    async def unhandled_error_handler(_, exc: Exception) -> JSONResponse:
        return error_response(
            500,
            {"type": type(exc).__name__},
            message="서버 오류로 요청을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.",
        )
