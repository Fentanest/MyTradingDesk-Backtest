from __future__ import annotations

from lean_app_route_service_support import StubService


class PendingService(StubService):
    async def get_status(self, job_id: str):
        return {"job_id": job_id, "state": "running", "result_available": False}
