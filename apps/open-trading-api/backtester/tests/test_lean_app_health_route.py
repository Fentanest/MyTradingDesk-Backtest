"""Health routing projects the actual initialized service configuration."""
from unittest.mock import Mock

from lean_app_client_test_support import ASGITestClient
from lean_backend.app import create_app
from lean_service_service_builder_support import build_test_service


def test_lean_health_routes_project_the_initialized_service(tmp_path):
    service = build_test_service(tmp_path, gateway=Mock(), max_concurrent_runs=3)
    client = ASGITestClient(create_app(service))
    for route, status in (('/api/health', 'healthy'), ('/health/live', 'live'), ('/health/ready', 'ready')):
        response = client.get(route)
        assert response.status_code == 200
        assert response.json() == {
            'status': status, 'service': 'lean-backtester',
            'workspace_root': str(tmp_path / 'workspace'), 'data_root': str(tmp_path / 'data'),
            'max_concurrent_runs': 3,
        }
