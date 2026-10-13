from __future__ import annotations

from httpx import Response

from lean_app_default_client_support import build_default_test_client
from lean_app_delete_route_fetch_support import delete_job


def fetch_completed_job_delete() -> Response:
    client = build_default_test_client()
    return delete_job(client, "job-123")
