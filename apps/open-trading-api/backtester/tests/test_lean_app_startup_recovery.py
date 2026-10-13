from __future__ import annotations

from lean_backend.app import create_app
from lean_app_client_test_support import ASGITestClient
from lean_app_route_service_support import StubService


class RecoveringStubService(StubService):
    def __init__(self) -> None:
        super().__init__()
        self.recovery_calls = 0

    async def recover_stale_lean_containers(self) -> int:
        self.recovery_calls += 1
        return 0


def test_app_lifespan_recovers_stale_lean_containers_once() -> None:
    service = RecoveringStubService()

    with ASGITestClient(create_app(service)) as client:
        assert client.get("/api/health").status_code == 200

    assert service.recovery_calls == 1
