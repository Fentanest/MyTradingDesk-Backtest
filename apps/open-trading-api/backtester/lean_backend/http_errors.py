"""Track 12 FastAPI non-2xx envelope adapter; broker payloads are not owned here.

Envelope helper structure mirrors WTS ``apps/py-shared/mtd_shared/http_errors.py``
(``_default_status_message``, ``_message_from_details``, ``error_payload``,
``error_response``, ``install_error_handlers``) while preserving the backtester's
Korean guidance and ``backtest_user_errors.json`` mapping.
"""

from __future__ import annotations

import json
import logging
import re
from collections.abc import Callable
from datetime import date
from pathlib import Path
from typing import Any

from fastapi import FastAPI
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from starlette.exceptions import HTTPException as StarletteHTTPException

logger = logging.getLogger(__name__)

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

# 사용자 안내 규칙과 문구는 같은 폴더의 backtest_user_errors.json 하나가 정본이다
# (Rust core-engine 도 컴파일 시 같은 파일을 포함한다). 규칙 설명은 그 파일의 policy.
USER_ERRORS = json.loads(Path(__file__).with_name("backtest_user_errors.json").read_text(encoding="utf-8"))
REASON_MESSAGES: dict[str, str] = USER_ERRORS["codes"]
_CODE = re.compile(r"[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+")
_SYMBOL = re.compile(r"[A-Z0-9][A-Z0-9.\-]{0,11}")


def reason_code(reason: str) -> tuple[str | None, str]:
    """Split ``CODE: detail``. A symbol prefix such as ``005930:`` or ``AAPL:`` is not a code."""
    prefix, _, detail = reason.partition(":")
    if prefix in REASON_MESSAGES or _CODE.fullmatch(prefix):
        return prefix, detail.strip()
    return None, reason.strip()


# 한국어 안내 안에 섞이면 내부 진단으로 보는 흔적(규칙은 Rust backtest_api::has_internal_trace 와 같다).
_TRACE_MARKERS = ("`", "://", "Traceback", "Error", "Exception", "panicked", "()", "line ")
_FILE_SUFFIXES = (".py", ".rs", ".yaml", ".yml", ".json", ".csv", ".parquet", ".log")


def _has_internal_trace(text: str) -> bool:
    """Codes/snake_case keys, paths, file names, stack or exception markers, URLs."""
    if any(marker in text for marker in _TRACE_MARKERS):
        return True
    for token in text.split():
        bare = token.strip("()[]{}<>\"',.:;")
        if bare.startswith("/") or bare.count("/") >= 2 or bare.endswith(_FILE_SUFFIXES):
            return True
        if any("_" in word and any(c.isalpha() for c in word) for word in re.split(r"[^A-Za-z0-9_]", token)):
            return True
    return False


def _is_user_sentence(text: str) -> bool:
    prefix, separator, rest = text.partition(": ")
    if separator and _SYMBOL.fullmatch(prefix):
        text = rest
    return bool(text) and "가" <= text[0] <= "힣" and not _has_internal_trace(text)


def user_error(reason: str, path: str) -> tuple[str | None, str]:
    """Return (error_code, message) for ``path`` = preflight | strategy_read | job."""
    code, detail = reason_code(reason)
    if code in REASON_MESSAGES:
        if code == "INVESTOR_FLOW_UNAVAILABLE" and _is_user_sentence(detail):
            # Period coverage guidance (requested vs stored) is already user-facing.
            return code, USER_ERRORS["job_prefix"] + detail if path == "job" else detail
        message = REASON_MESSAGES[code]
        if code in ("KRX_FINALITY_PENDING", "KRX_REIMPORT_REQUIRED", "KRX_PROOF_UNAVAILABLE"):
            match = re.fullmatch(r"([A-Za-z0-9]{6}): ([0-9]{4}-[0-9]{2}-[0-9]{2})", detail)
            if not match:
                return code, USER_ERRORS["generic"][path]
            symbol, day = match.groups()
            try:
                date.fromisoformat(day)
            except ValueError:
                return code, USER_ERRORS["generic"][path]
            message = message.replace("{symbol}", symbol).replace("{date}", day)
        return code, USER_ERRORS["job_prefix"] + message if path == "job" else message
    if _is_user_sentence(detail):
        return code, detail
    return code, USER_ERRORS["generic"][path]


def with_code(code: str, reason: str) -> str:
    """Keep a reason's own code; add ``code`` only to an uncoded reason."""
    return reason if reason_code(reason)[0] else f"{code}: {reason}"


def error_code(status: int) -> str:
    return HTTP_ERROR_CODES.get(status, "http_error")


def _default_status_message(status: int) -> str:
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


def _message_from_details(
    details: Any,
    status: int,
    *,
    default_message_resolver: Callable[[int], str] | None = None,
) -> str:
    if isinstance(details, str) and details.strip():
        return details.strip()
    if isinstance(details, dict):
        for key in ("message", "detail", "error"):
            value = details.get(key)
            if isinstance(value, str) and value.strip():
                return value.strip()
    resolver = default_message_resolver or _default_status_message
    return resolver(status)


def error_payload(
    status: int,
    details: Any = None,
    *,
    message: str | None = None,
    code: str | None = None,
    default_message_resolver: Callable[[int], str] | None = None,
) -> dict[str, Any]:
    return {
        "code": code or error_code(status),
        "message": message
        or _message_from_details(
            details,
            status,
            default_message_resolver=default_message_resolver,
        ),
        "details": details,
    }


def error_response(
    status: int,
    details: Any = None,
    *,
    message: str | None = None,
    code: str | None = None,
    default_message_resolver: Callable[[int], str] | None = None,
) -> JSONResponse:
    return JSONResponse(
        status_code=status,
        content=error_payload(
            status,
            details,
            message=message,
            code=code,
            default_message_resolver=default_message_resolver,
        ),
    )


def validation_details(errors: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """JSON-safe copy of FastAPI's validation list (``ctx`` may hold the raised exception)."""
    return [{"loc": list(e.get("loc", ())), "msg": str(e.get("msg", "")), "type": str(e.get("type", ""))} for e in errors]


def validation_message(errors: list[dict[str, Any]]) -> str:
    """First validator sentence when it is user guidance; otherwise the generic 422 message."""
    for error in errors:
        reason = str(error.get("msg", "")).removeprefix("Value error, ")
        if _is_user_sentence(reason):
            return reason
    return _message_from_details(None, 422)


def install_error_handlers(
    app: FastAPI,
    *,
    validation_details_fn: Callable[[list[dict[str, Any]]], Any] | None = None,
    validation_message_fn: Callable[[Any], str] | None = None,
    on_validation_error: Callable[[Any], None] | None = None,
    unhandled_message: str = "서버 오류로 요청을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.",
) -> None:
    details_builder = validation_details_fn or validation_details
    message_builder = validation_message_fn or validation_message

    @app.exception_handler(RequestValidationError)
    async def validation_error_handler(_, exc: RequestValidationError) -> JSONResponse:
        details = details_builder(exc.errors())
        if on_validation_error is not None:
            on_validation_error(details)
        else:
            logger.warning("request validation failed: %s", details)
        return error_response(422, details, message=message_builder(details))

    @app.exception_handler(StarletteHTTPException)
    async def http_error_handler(_, exc: StarletteHTTPException) -> JSONResponse:
        return error_response(exc.status_code, exc.detail)

    @app.exception_handler(Exception)
    async def unhandled_error_handler(_, exc: Exception) -> JSONResponse:
        return error_response(
            500,
            {"type": type(exc).__name__},
            message=unhandled_message,
        )
