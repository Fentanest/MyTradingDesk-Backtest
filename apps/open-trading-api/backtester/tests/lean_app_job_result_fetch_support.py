from __future__ import annotations

from httpx import Response

from lean_app_default_client_support import build_default_test_client
from lean_app_result_route_fetch_support import fetch_job_result


def fetch_completed_job_result() -> Response:
    client = build_default_test_client()
    return fetch_job_result(client, "job-123")
