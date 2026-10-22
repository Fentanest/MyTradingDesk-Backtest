"""Authenticated client for the central LS REST egress.

Callers submit a logical TR/body; they never choose an upstream URL or carry LS
OAuth credentials.  Coordinator retries reuse one request_id, so the server can
deduplicate a lost coordinator response without duplicating broker traffic.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import os
from pathlib import Path
import random
import time
import urllib.error
import urllib.request
from typing import Mapping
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
    return Path(__file__).resolve().parents[1] / "data" / "secrets" / "ls-coordinator" / "ls-coordinator-repair-operator.key"


class Coordinator:
    def __init__(self, caller: str, base_url: str | None = None):
        self.caller = caller
        self.base = (base_url or os.environ.get("LS_COORDINATOR_URL") or f"http://127.0.0.1:{os.environ.get('LS_COORDINATOR_PORT', '3096')}").strip().rstrip("/")
        if not self.base:
            raise RuntimeError("LS_COORDINATOR_URL이 비어 있어 LS REST를 전송할 수 없음")
        try:
            self._secret = _default_secret_path().read_bytes().strip()
        except OSError as exc:
            raise RuntimeError("LS coordinator auth secret을 읽을 수 없음") from exc
        if len(self._secret) < 32:
            raise RuntimeError("LS coordinator auth secret이 너무 짧음")

    def _post_json(self, path: str, payload: Mapping[str, object], timeout: float, *, retry: bool = True) -> dict:
        body = json.dumps(payload, separators=(",", ":")).encode()
        signature = hmac.new(self._secret, body, hashlib.sha256).hexdigest()
        last_error: BaseException | None = None
        attempts = 4 if retry else 1
        for attempt in range(attempts):
            request = urllib.request.Request(
                f"{self.base}{path}", data=body, method="POST",
                headers={"content-type": "application/json", "X-LS-Signature": signature},
            )
            try:
                with urllib.request.urlopen(request, timeout=timeout) as response:
                    return json.loads(response.read().decode())
            except urllib.error.HTTPError as exc:
                response_body = exc.read().decode(errors="replace")[:240]
                if exc.code < 500:
                    raise RuntimeError(f"LS coordinator {path} HTTP {exc.code}: {response_body}") from None
                last_error = RuntimeError(f"LS coordinator {path} HTTP {exc.code}: {response_body}")
            except (urllib.error.URLError, TimeoutError, OSError) as exc:
                last_error = exc
            if attempt + 1 >= attempts:
                break
            delay = min(0.2 * (2**attempt), 2.0) * random.uniform(0.8, 1.2)
            time.sleep(delay)
        raise RuntimeError(f"LS coordinator {path} retries exhausted: {last_error}") from None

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
        order = tr.upper() in {"CSPAT00601", "CSPAT00701", "CSPAT00801", "COSAT00301", "COSAT00311"}
        response = self._post_json(
            "/v2/execute",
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
        encoded = json.dumps(payload, separators=(",", ":")).encode() if not isinstance(payload, str) else payload.encode()
        status = int(response.get("status") or 0)
        if bool(response.get("outcome_unknown")) or not 200 <= status < 300:
            raise LSCoordinatedHTTPError(tr, status, encoded.decode(errors="replace"), outcome_unknown=bool(response.get("outcome_unknown")))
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
