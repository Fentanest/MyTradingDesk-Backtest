from __future__ import annotations

from lean_app_client_test_support import ASGITestClient, build_test_client
from lean_app_route_service_support import StubService


def build_default_test_client() -> ASGITestClient:
    return build_test_client(StubService())
