from __future__ import annotations

from httpx import Response

from lean_app_default_client_support import build_default_test_client


def fetch_health_response() -> Response:
    client = build_default_test_client()
    return client.get("/api/health")
