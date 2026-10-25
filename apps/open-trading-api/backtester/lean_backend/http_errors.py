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
        403: "요청 권한이 없습니다. 관리자에게 문의해 주세요.",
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
