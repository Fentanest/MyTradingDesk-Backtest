from __future__ import annotations

from lean_app_client_test_support import ASGITestClient, build_test_client
from lean_app_result_service_support import PendingService


def build_pending_test_client() -> ASGITestClient:
    return build_test_client(PendingService())
