"""Track 12 healthcheck contract.

Compose orders HTTP backends by readiness, while the container restart policy
observes process liveness. UI reachability and datastore-native probes stay in
their established form; turning UI page loads into backend readiness probes was
rejected because it would erase those distinct failure signals.
"""

from __future__ import annotations

from pathlib import Path

import yaml


ROOT = Path(__file__).resolve().parents[2]


def _services() -> dict:
    return yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))["services"]


def _health_command(service: dict) -> str:
    return " ".join(service["healthcheck"]["test"])


def test_compose_healthcheck_inventory_and_policy_are_explicit() -> None:
    services = _services()
    probed = {name: service for name, service in services.items() if "healthcheck" in service}
    assert len(probed) == 6

    readiness_paths = {
        "lean-backtester": "/health/ready",
        "ls-coordinator": "/health/ready",
        "api-gateway": "/health/ready",
        "core-engine": "/health/ready",
    }
    for name, path in readiness_paths.items():
        assert path in _health_command(probed[name]), name
        assert probed[name]["restart"] == "unless-stopped", name

    # Cold-start measurements include the coordinator firewall source-set gate
    # and the feed's full 31-shard rebuild. Shorter grace periods caused
    # deploy --wait to fail immediately before both services self-recovered.
    assert probed["ls-coordinator"]["healthcheck"]["start_period"] == "60s"
    # BT-BOOT-FAST: temporary grace covers the observed 40+ minute recovery.
    # Shrink grace and compose wait together only after measured acceptance.
    assert probed["core-engine"]["healthcheck"]["start_period"] == "3000s"
    # Gateway aggregates three sequential 4s probes and its own calendar check.
    assert probed["api-gateway"]["healthcheck"]["timeout"] == "15s"
    assert probed["api-gateway"]["healthcheck"]["interval"] == "20s"

    preserved_probes = {
        "backtester-ui": "/backtest",
        "web-gateway": "http://127.0.0.1:8080/",
    }
    for name, marker in preserved_probes.items():
        assert marker in _health_command(probed[name]), name

    assert set(probed) == set(readiness_paths) | set(preserved_probes)
    # nxt-archiver 는 HTTP 서버가 없는 상주 일일 스케줄러 데몬(nxt-archive-daily.py)이라 검사할
    # 응답 경로가 없고, 프로세스 생존은 `restart: unless-stopped` 가 관할한다(총괄 승인).
    assert "healthcheck" not in services["nxt-archiver"]


def test_every_http_backend_exposes_live_ready_and_legacy_aliases() -> None:
    source_markers = {
        "apps/open-trading-api/backtester/lean_backend/app.py": (
            '"/health/live"',
            '"/health/ready"',
            '"/api/health"',
        ),
        "apps/open-trading-api/api-gateway-go/handlers/health.go": (
            '"/health/live"',
            '"/health/ready"',
            '"/api/health"',
        ),
        "apps/open-trading-api/core-engine-rust/src/main.rs": (
            '"/health/live"',
            '"/health/ready"',
            '"/api/health"',
        ),
        "apps/open-trading-api/ls-coordinator/main.go": (
            '"GET /health/live"',
            '"GET /health/ready"',
            '"GET /health"',
        ),
    }
    for relative, markers in source_markers.items():
        source = (ROOT / relative).read_text(encoding="utf-8")
        for marker in markers:
            assert marker in source, (relative, marker)


def test_gateway_readiness_lockstep_and_web_entrypoint() -> None:
    health = (
        ROOT / "apps/open-trading-api/api-gateway-go/handlers/health.go"
    ).read_text(encoding="utf-8")
    nginx = (ROOT / "apps/web-gateway/nginx.conf").read_text(encoding="utf-8")

    for upstream in ("rust", "lean", "ls_coordinator"):
        assert f'probeUpstream("{upstream}"' in health
    assert health.count('"/health/ready"') == 4
    for removed in ("tradingagents", "context_service"):
        assert f'probeUpstream("{removed}"' not in health
    assert "temporary_order_policy" not in health
    assert "n18_supervised" not in health
    assert "location /health" in nginx
    assert "proxy_pass $up_health$request_uri" in nginx
