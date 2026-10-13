from __future__ import annotations

from httpx import Response

from lean_app_missing_delete_fetch_support import fetch_missing_job_delete
from lean_app_missing_result_fetch_support import fetch_missing_job_result
from lean_app_missing_status_fetch_support import fetch_missing_job_status


def fetch_missing_job_route_responses() -> tuple[Response, Response, Response]:
    status = fetch_missing_job_status()
    result = fetch_missing_job_result()
    deleted = fetch_missing_job_delete()
    return status, result, deleted
