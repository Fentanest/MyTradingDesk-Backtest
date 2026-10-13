from __future__ import annotations

from httpx import Response

from lean_app_failed_client_support import build_failed_test_client
from lean_app_result_route_fetch_support import fetch_job_result


def fetch_failed_result_response() -> Response:
    client = build_failed_test_client()
    return fetch_job_result(client, "job-123")
