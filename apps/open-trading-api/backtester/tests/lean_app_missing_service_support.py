from __future__ import annotations

from lean_app_route_service_support import StubService


class MissingService(StubService):
    async def get_status(self, job_id: str):
        return None

    async def delete(self, job_id: str):
        return False
