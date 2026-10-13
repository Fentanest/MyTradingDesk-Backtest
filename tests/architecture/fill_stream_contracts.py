"""F2-1 internal fill stream boundary; live behavior is covered by Go tests."""

from pathlib import Path
import re

import yaml


ROOT = Path(__file__).resolve().parents[2]
GO = ROOT / "apps/open-trading-api/api-gateway-go"


def test_internal_fill_route_is_dormant_in_candle_startup():
    main = (GO / "main.go").read_text()
    assert "handlers.RegisterFillStreamInternal(app, deps)" not in main
    assert "handlers.ConfigureFillStream(deps)" not in main


def test_web_gateway_has_no_internal_location():
    nginx = (ROOT / "apps/web-gateway/nginx.conf").read_text()
    # Inspect declarations, not comments mentioning the internal route.
    assert not re.search(r"^\s*location\s+(?:=\s*)?/internal(?:/|\s|\{)", nginx, re.M)




def test_compose_shares_a_file_path_and_no_inline_fill_secret():
    services = yaml.safe_load((ROOT / "docker-compose.yml").read_text())["services"]
    gateway = services["api-gateway"]
    core = services["core-engine"]
    # The candle gateway has no fill endpoint or fill-only credential mount.
    assert "ls_coordinator_api_gateway" in gateway["secrets"]  # LS calendar caller
    assert "ls_coordinator_api_gateway" not in core["secrets"]
    assert "ls_coordinator_core_engine" in core["secrets"]
    assert "ls_coordinator_ingestion" in core["secrets"]
    for service in (gateway, core):
        assert "FILL_STREAM_SECRET_FILE" not in service["environment"]
        assert "FILL_STREAM_SECRET" not in service["environment"]
