from __future__ import annotations

from lean_app_route_fetch_support import fetch_health_response


def test_lean_app_health_route_exposes_service_name() -> None:
    health = fetch_health_response()

    assert health.status_code == 200
    assert health.json()["service"] == "lean-backtester"


def test_lean_app_exposes_standard_live_and_ready_routes() -> None:
    from fastapi.testclient import TestClient

    from lean_backend.app import create_app
    from lean_app_route_service_support import StubService

    client = TestClient(create_app(StubService()))
    assert client.get("/health/live").json()["status"] == "live"
    assert client.get("/health/ready").json()["status"] == "ready"
