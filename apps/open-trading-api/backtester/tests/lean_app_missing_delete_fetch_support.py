from __future__ import annotations

from httpx import Response

from lean_app_missing_client_support import build_missing_test_client
from lean_app_delete_route_fetch_support import delete_job


def fetch_missing_job_delete() -> Response:
    client = build_missing_test_client()
    return delete_job(client, "job-404")
