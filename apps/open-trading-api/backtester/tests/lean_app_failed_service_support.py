from __future__ import annotations

from lean_app_route_service_support import StubService


class FailedService(StubService):
    async def get_status(self, job_id: str):
        return {
            "job_id": job_id,
            "state": "failed",
            "result_available": False,
            "error": "lean failed",
        }
