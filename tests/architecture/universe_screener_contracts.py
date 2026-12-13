"""BT #82-A: shared universe snapshot schema and web-gateway allowlist contracts."""

from __future__ import annotations

import json
import re
from pathlib import Path

import jsonschema
import pytest

ROOT = Path(__file__).resolve().parents[2]
SCHEMA_PATH = ROOT / "contracts/universe/universe-snapshot.schema.json"
NGINX = (ROOT / "apps/web-gateway/nginx.conf").read_text(encoding="utf-8")

VALID = {
    "schema_version": "1.0", "id": "pit-kr-20240102", "name": "KR PIT", "market": "kr",
    "kind": "static_pit", "created_at": "2026-12-13T00:00:00Z", "as_of": "2024-01-02",
    "source": {"preset": "collection-targets", "pit_eligible": True, "filters": {"min_price": 1000}},
    "symbols": [{"code": "005930", "name": "삼성전자", "exchange": "KOSPI", "exchange_name": "KOSPI"}],
}


def _validator() -> jsonschema.Draft202012Validator:
    schema = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))
    jsonschema.Draft202012Validator.check_schema(schema)
    return jsonschema.Draft202012Validator(schema)


def test_universe_schema_accepts_example_snapshot() -> None:
    _validator().validate(VALID)
    _validator().validate({**VALID, "as_of": None, "kind": "current_snapshot", "market": "us"})


@pytest.mark.parametrize("mutate", [
    lambda d: d.update(schema_version="2.0"),
    lambda d: d.update(market="jp"),
    lambda d: d.update(kind="live"),
    lambda d: d.update(id="../evil"),
    lambda d: d.update(symbols=[]),
    lambda d: d.update(extra=1),
    lambda d: d.update(as_of="2024/01/02"),
    lambda d: d["symbols"][0].update(market_cap=1),
])
def test_universe_schema_rejects_invalid_snapshots(mutate) -> None:
    doc = json.loads(json.dumps(VALID))
    mutate(doc)
    assert list(_validator().iter_errors(doc))


def _location(pattern: str) -> str:
    match = re.search(r"location (?:= |~ )" + re.escape(pattern) + r"[^{]*\{(.*?)\n        \}", NGINX, re.S)
    assert match, pattern
    return match.group(1)


def test_nginx_exposes_screener_and_universes_without_opening_backtest_delete() -> None:
    screener = _location("/api/screener/run")
    assert "limit_except POST { deny all; }" in screener and "api-gateway:2997" in screener
    universes = _location('"^/api/universes')
    assert "limit_except GET POST DELETE { deny all; }" in universes
    # Backtest job deletion must stay closed: no location reaches DELETE on /api/backtest/<job>.
    for block in re.finditer(r"location [^{]*/api/backtest[^{]*\{(.*?)\n        \}", NGINX, re.S):
        assert "DELETE" not in block.group(1)
