from __future__ import annotations

from httpx import Response

from lean_app_job_delete_fetch_support import fetch_completed_job_delete
from lean_app_job_result_fetch_support import fetch_completed_job_result
from lean_app_job_status_fetch_support import fetch_completed_job_status


def fetch_job_route_responses() -> tuple[Response, Response, Response]:
    status = fetch_completed_job_status()
    result = fetch_completed_job_result()
    deleted = fetch_completed_job_delete()
    return status, result, deleted
