"""Track 12 HTTP error envelope, fixture, exclusion, and parser lockstep."""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONTRACT = ROOT / "apps/open-trading-api/contracts/http-error-contract.json"

def _contract() -> dict:
    return json.loads(CONTRACT.read_text(encoding="utf-8"))

def test_error_code_mapping_and_service_fixtures_are_complete() -> None:
    contract = _contract()
    assert contract["envelope"] == ["code", "message", "details"]
    assert contract["required"] == ["code", "message", "details"]
    assert contract["codes"] == {
        "400": "invalid_request",
        "401": "unauthorized",
        "403": "forbidden",
        "404": "not_found",
        "405": "method_not_allowed",
        "409": "conflict",
        "422": "validation_error",
        "429": "rate_limited",
        "500": "internal_error",
        "502": "upstream_error",
        "503": "service_unavailable",
        "504": "upstream_timeout",
    }
    fixtures = contract["fixtures"]
    assert {item["service"] for item in fixtures} == {
        "api-gateway",
        "core-engine",
        "context-service",
        "tradingagents-web",
        "lean-backtester",
        "ls-coordinator",
        "ls-market-feed",
        "market-screener",
    }
    assert {400, 404, 409, 422, 500} <= {item["status"] for item in fixtures}
    for fixture in fixtures:
        assert set(fixture["expected"]) == {"code", "message", "details"}
        assert fixture["expected"]["message"].strip()
        assert fixture["expected"]["code"] == contract["codes"][str(fixture["status"])]

def test_runtime_adapters_and_exclusions_are_narrow_and_explicit() -> None:
    python_adapters = [
        ROOT / "apps/open-trading-api/backtester/lean_backend/http_errors.py",
    ]
    for adapter in python_adapters:
        source = adapter.read_text(encoding="utf-8")
        for code in _contract()["codes"].values():
            assert code in source, (adapter, code)
        assert '"message":' in source
        assert '"details":' in source

    preserve_references = {
        path.relative_to(ROOT).as_posix()
        for path in (ROOT / "apps").rglob("*.go")
        if "preserveBrokerError(" in path.read_text(encoding="utf-8")
    }
    assert preserve_references == {
        "apps/open-trading-api/api-gateway-go/handlers/error_envelope.go",
        "apps/open-trading-api/api-gateway-go/handlers/error_envelope_test.go",
        "apps/open-trading-api/api-gateway-go/handlers/proxy.go",
    }
    rust_adapter = (
        ROOT / "apps/open-trading-api/core-engine-rust/src/http_error.rs"
    ).read_text(encoding="utf-8")
    assert 'status == StatusCode::BAD_GATEWAY && path.starts_with("/api/ls/")' in rust_adapter

def test_frontend_shared_error_parser_generated_mirrors_are_lockstep() -> None:
    source = (
        ROOT / "apps/open-trading-api/frontend-shared/src/api/client-core.ts"
    ).read_text(encoding="utf-8")
    for relative in (
        "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/api/client-core.ts",
        "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/client-core.ts",
    ):
        assert (ROOT / relative).read_text(encoding="utf-8") == source
    for marker in (
        "message",
        "detail",
        "error",
        "details",
        "error_code",
        "rsp_cd",
        "msg_cd",
        "rt_cd",
    ):
        assert marker in source
