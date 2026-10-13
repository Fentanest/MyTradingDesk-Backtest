from __future__ import annotations

from lean_app_health_submit_service_support import HealthSubmitService
from lean_app_job_route_service_support import JobRouteService


class StubService(HealthSubmitService, JobRouteService):
    pass
