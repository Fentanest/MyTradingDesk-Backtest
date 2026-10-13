from __future__ import annotations

from httpx import Response

from lean_app_missing_client_support import build_missing_test_client
from lean_app_status_route_fetch_support import fetch_job_status


def fetch_missing_job_status() -> Response:
    client = build_missing_test_client()
    return fetch_job_status(client, "job-404")
