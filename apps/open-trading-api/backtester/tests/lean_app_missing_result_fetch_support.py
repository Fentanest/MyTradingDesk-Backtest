from __future__ import annotations

from httpx import Response

from lean_app_missing_client_support import build_missing_test_client
from lean_app_result_route_fetch_support import fetch_job_result


def fetch_missing_job_result() -> Response:
    client = build_missing_test_client()
    return fetch_job_result(client, "job-404")
