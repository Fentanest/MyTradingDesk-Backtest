from __future__ import annotations

from httpx import Response

from lean_app_default_client_support import build_default_test_client
from lean_app_status_route_fetch_support import fetch_job_status


def fetch_completed_job_status() -> Response:
    client = build_default_test_client()
    return fetch_job_status(client, "job-123")
