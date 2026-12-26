"""Shared authenticated LS coordinator HTTP core (WTS/BT byte 0-diff).

Callers submit a logical TR/body; they never choose an upstream URL or carry LS
OAuth credentials. Coordinator retries reuse one request_id, so the server can
deduplicate a lost coordinator response without duplicating broker traffic.
Repository-specific extensions (WTS websocket session management) subclass
Coordinator in their own script.
"""

from __future__ import annotations

from http.client import HTTPException
import hashlib
import hmac
import json
import os
from pathlib import Path
import random
import time
from typing import Mapping
import urllib.error
import urllib.request
from uuid import uuid4


class LSCoordinatedHTTPError(RuntimeError):
    def __init__(self, tr: str, status: int, body: str, *, outcome_unknown: bool = False):
        super().__init__(f"LS {tr} HTTP {status}: {body[:200]}")
        self.status = status
        self.body = body
        self.outcome_unknown = outcome_unknown


def _default_secret_path() -> Path:
    explicit = os.environ.get("LS_COORDINATOR_AUTH_SECRET_FILE", "").strip()
    if explicit:
        return Path(explicit)
    container = Path("/run/secrets/ls_coordinator_repair_operator")
    if container.exists():
        return container
    # This module lives in <repo>/scripts/_mtd_common; keep the historical path.
    return (
        Path(__file__).resolve().parents[2]
        / "data"
        / "secrets"
        / "ls-coordinator"
        / "ls-coordinator-repair-operator.key"
    )


class Coordinator:
    EXECUTE_PATH = "/v2/execute"
    # Subclasses may opt into non-retry classification for order TR identifiers.
    ORDER_TRS: frozenset[str] = frozenset()
    # WTS overrides this with its WSSessionError; BT keeps None.
    ws_error_class: type[Exception] | None = None

    def __init__(self, caller: str, base_url: str | None = None):
        self.caller = caller
        self.base = (
            base_url
            or os.environ.get("LS_COORDINATOR_URL")
            or "http://127.0.0.1:2996"
        ).strip().rstrip("/")
        if not self.base:
            raise RuntimeError("LS_COORDINATOR_URL이 비어 있어 LS REST를 전송할 수 없음")
        try:
            self._secret = _default_secret_path().read_bytes().strip()
        except OSError as exc:
            raise RuntimeError("LS coordinator auth secret을 읽을 수 없음") from exc
        if len(self._secret) < 32:
            raise RuntimeError("LS coordinator auth secret이 너무 짧음")

    def _ws_error(self, *args, **kwargs):
        error_cls = self.ws_error_class
        if error_cls is None:
            return RuntimeError("websocket session support unavailable")
        return error_cls(*args, **kwargs)

    def _retry_delay(self, attempt: int) -> float:
        return min(0.2 * (2**attempt), 2.0) * random.uniform(0.8, 1.2)

    def _post_json(
        self, path: str, payload: Mapping[str, object], timeout: float, *, retry: bool = True
    ) -> dict:
        body = json.dumps(payload, separators=(",", ":")).encode()
        signature = hmac.new(self._secret, body, hashlib.sha256).hexdigest()
        last_error: BaseException | None = None
        attempts = 4 if retry else 1
        ws_request = (
            path == "/v2/ws-sessions"
            or "ws_session_schema_version" in payload
        ) and self.ws_error_class is not None
        for attempt in range(attempts):
            request = urllib.request.Request(
                f"{self.base}{path}",
                data=body,
                method="POST",
                headers={"content-type": "application/json", "X-LS-Signature": signature},
            )
            try:
                with urllib.request.urlopen(request, timeout=timeout) as response:
                    return json.loads(response.read().decode())
            except urllib.error.HTTPError as exc:
                if ws_request:
                    try:
                        response_body = exc.read().decode(errors="replace")
                    except (HTTPException, OSError):
                        raise self._ws_error(exc.code, "coordinator_transport_error") from None
                    raise self.ws_error_class.from_http(exc.code, response_body) from None
                response_body = exc.read().decode(errors="replace")[:240]
                if exc.code < 500:
                    raise RuntimeError(
                        f"LS coordinator {path} HTTP {exc.code}: {response_body}"
                    ) from None
                last_error = RuntimeError(
                    f"LS coordinator {path} HTTP {exc.code}: {response_body}"
                )
            except (urllib.error.URLError, TimeoutError, OSError) as exc:
                if ws_request:
                    raise self._ws_error(None, "coordinator_transport_error") from None
                last_error = exc
            except (ValueError, HTTPException):
                if ws_request:
                    raise self._ws_error(None, "invalid_coordinator_response") from None
                raise
            if attempt + 1 >= attempts:
                break
            time.sleep(self._retry_delay(attempt))
        raise RuntimeError(
            f"LS coordinator {path} retries exhausted: {last_error}"
        ) from None

    def execute(
        self,
        *,
        tr: str,
        lane: str,
        body: Mapping[str, object],
        cursor: str = "",
        work_unit: str = "",
        continuation_key: str = "",
        continuation: bool = False,
        timeout: float = 45,
    ) -> bytes:
        request_id = f"{self.caller}-{uuid4().hex}"
        order = tr.upper() in getattr(self, "ORDER_TRS", frozenset())
        response = self._post_json(
            self.EXECUTE_PATH,
            {
                "request_id": request_id,
                "caller": self.caller,
                "tr": tr,
                "lane": lane,
                "logical_work_id": work_unit or tr,
                "cursor": cursor,
                "profile": "prod",
                "continuation_key": continuation_key,
                "continuation": continuation,
                "body": dict(body),
            },
            timeout,
            retry=not order,
        )
        payload = response.get("payload")
        encoded = (
            json.dumps(payload, separators=(",", ":")).encode()
            if not isinstance(payload, str)
            else payload.encode()
        )
        status = int(response.get("status") or 0)
        if bool(response.get("outcome_unknown")) or not 200 <= status < 300:
            raise LSCoordinatedHTTPError(
                tr,
                status,
                encoded.decode(errors="replace"),
                outcome_unknown=bool(response.get("outcome_unknown")),
            )
        return encoded

    def complete(self, tr: str, lane: str, work_unit: str) -> None:
        # v2 transport reports every logical attempt terminally in the same process.
        _ = (tr, lane, work_unit)

    def read(
        self,
        request: urllib.request.Request,
        *,
        tr: str,
        lane: str,
        cursor: str = "",
        work_unit: str = "",
        timeout: float = 45,
        done: bool = False,
    ) -> bytes:
        """Compatibility shim while host tools shed URL/header construction."""
        _ = done
        try:
            body = json.loads((request.data or b"{}").decode())
        except (json.JSONDecodeError, UnicodeDecodeError) as exc:
            raise RuntimeError("LS v2 body must be JSON") from exc
        continuation = request.get_header("tr_cont_key") or ""
        return self.execute(
            tr=tr,
            lane=lane,
            body=body,
            cursor=cursor,
            work_unit=work_unit,
            continuation_key=continuation,
            continuation=bool(continuation),
            timeout=timeout,
        )
