from __future__ import annotations

from httpx import Response

from lean_app_pending_client_support import build_pending_test_client
from lean_app_result_route_fetch_support import fetch_job_result


def fetch_pending_result_response() -> Response:
    client = build_pending_test_client()
    return fetch_job_result(client, "job-123")
