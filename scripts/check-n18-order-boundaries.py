#!/usr/bin/env python3
"""N18 source inventory and packaging gate (Codx).

Search every tracked/new repository source with an executable extension. Exact
reviewed paths below own the exceptions; discovering a path never approves it.
Library/sample exclusions are not a claim that those paths are protected.
Runtime counter tests, rather than grep, prove that admitted senders run gates.
"""
import hashlib
import json
import re
import subprocess
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
BASE = "apps/open-trading-api/"
EXTENSIONS = {".go", ".rs", ".py", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".sh", ".bash"}
SIGNAL = re.compile(r"submit_order\(|submit_cancel\(|submit_raw_post\(|PrepareSupervised|SubmitSupervised|n18_supervised|/stock/order|/api/dostk/ordr|/api/v1/orders|/uapi/domestic-stock/v1/trading/order-")

# Manually reviewed ownership inventory. No directory or glob grants authority.
GROUPS = {
    "protected_runtime": ("Codx: gateway/core/central LS egress", "N18 actual transport and admission boundaries", [
        "ls-coordinator/egress.go",

        "api-gateway-go/handlers/operator_security.go",
        "api-gateway-go/kiwoom/client.go", "api-gateway-go/kiwoom/n18_supervised.go",
        "api-gateway-go/ls/n18_supervised.go", "api-gateway-go/toss/client.go",
        "api-gateway-go/toss/n18_identity.go", "api-gateway-go/toss/n18_supervised.go",
        "order-guard-go/wire.go", "order-guard-go/prepared.go", "order-guard-go/draft.go",
        "order-guard-go/supervised.go", "order-guard-go/evidence.go",
    ]),
    "generated_registration": ("Codx: codegen inputs/registry", "Generated registration delegates to guarded proxyPostTR; never edit generated output", [
    ]),
    "test_fixture": ("Codx: focused regression owners", "Loopback or synthetic command fixtures, not production bypasses", [
        "order-guard-go/n18_test.go",
        "order-guard-go/egress_test.go", "order-guard-go/interim_regression_test.go",

        "api-gateway-go/ls/client_v2_test.go", "api-gateway-go/ls/n18_supervised_test.go",
        "api-gateway-go/kiwoom/client_test.go", "api-gateway-go/kiwoom/n18_test.go",
        "api-gateway-go/kiwoom/n18_supervised_test.go", "api-gateway-go/kis/client_test.go",
        "api-gateway-go/kis/halt_status_test.go",

        "api-gateway-go/toss/n18_test.go",
        "api-gateway-go/toss/n18_supervised_test.go",
    ]),
    "excluded_library": ("Codx: strategy-builder/backtester", "N18 §3-5 explicitly excludes direct library execution; operational attachment requires new gate intake", [
        "strategy_builder/core/order_executor.py", "strategy_builder/core/data_fetcher.py",
        "backtester/kis_backtest/client.py", "backtester/kis_backtest/providers/base.py",
        "backtester/kis_backtest/providers/kis/brokerage.py", "backtester/kis_backtest/providers/kis/constants.py",
    ]),
    "excluded_sample": ("Codx: vendored KIS examples", "N18 §3-5 explicit direct sample/legacy execution exclusions", [
        "legacy/rest/kis_api.py", "legacy/Sample01/kis_domstk.py",
        "examples_user/domestic_stock/domestic_stock_functions.py",
        "examples_llm/domestic_stock/order_cash/order_cash.py",
        "examples_llm/domestic_stock/order_credit/order_credit.py",
        "examples_llm/domestic_stock/order_rvsecncl/order_rvsecncl.py",
        "examples_llm/domestic_stock/order_resv/order_resv.py",
        "examples_llm/domestic_stock/order_resv_rvsecncl/order_resv_rvsecncl.py",
        "examples_llm/domestic_stock/order_resv_ccnl/order_resv_ccnl.py",
    ]),
}
# Repository-relative exact paths; the signal appears only inside absence assertions.
ABSENCE_ASSERTIONS = [
    "tests/architecture/candle_startup_contracts.py",
    "tests/architecture/healthcheck_contracts.py",
]
# Candle compose: the gateway caller identity stays with its coordinator verifier and gateway caller.
N18_AUTH_OWNERS = {"ls-coordinator", "api-gateway"}

def main() -> int:
    ownership = {}
    for category, (owner, purpose, paths) in GROUPS.items():
        for path in paths:
            full = BASE + path
            assert full not in ownership and "*" not in full
            ownership[full] = {"category": category, "owner": owner, "purpose": purpose}
    ownership["scripts/check-n18-order-boundaries.py"] = {"category": "architecture_check", "owner": "Codx", "purpose": "This exact-path inventory and repository-wide search"}
    for path in ABSENCE_ASSERTIONS:
        assert path not in ownership
        ownership[path] = {"category": "absence_assertion", "owner": "Codx", "purpose": "Candle architecture test naming deleted N18 modules only to assert their absence"}
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT).decode().split("\0")
    found, failures = [], []
    checked = 0
    for relative in sorted(set(tracked)):
        path = ROOT / relative
        if path.suffix not in EXTENSIONS or not path.is_file():
            continue
        checked += 1
        if SIGNAL.search(path.read_text(encoding="utf-8", errors="replace")):
            if relative not in ownership:
                failures.append(f"unreviewed mutation surface: {relative}")
            else:
                found.append({"path": relative, **ownership[relative]})
    policy = ROOT / BASE / "contracts/temporary-order-policy.json"
    revision = hashlib.sha256(policy.read_bytes()).hexdigest()
    for service in ["api-gateway-go", "core-engine-rust", "ls-coordinator"]:
        dockerfile = (ROOT / BASE / service / "Dockerfile").read_text()
        if "COPY contracts/temporary-order-policy.json /app/contracts/temporary-order-policy.json" not in dockerfile:
            failures.append(f"policy missing from {service} runtime image")
    for service in ["api-gateway-go", "ls-coordinator"]:
        if "replace github.com/fentanest/mytradingdesk/order-guard-go => ../order-guard-go" not in (ROOT / BASE / service / "go.mod").read_text():
            failures.append(f"common guard module not bound: {service}")
    compose = yaml.safe_load((ROOT / "docker-compose.yml").read_text())
    services = compose["services"]
    holders = {name for name, service in services.items() if "ls_coordinator_api_gateway" in (service.get("secrets") or [])}
    for name in sorted(holders - N18_AUTH_OWNERS):
        failures.append(f"N18 auth mount escaped its actual egress owner: {name}")
    for name in sorted(N18_AUTH_OWNERS - holders):
        failures.append(f"N18 auth mount missing from its owner: {name}")
    build = services["ls-coordinator"]["build"]
    if build["context"] != "./apps/open-trading-api" or build["dockerfile"] != "ls-coordinator/Dockerfile":
        failures.append("LS coordinator build context cannot package common module/policy")
    print(json.dumps({"source_files_searched": checked, "policy_revision": revision, "matches": found, "failures": failures}, ensure_ascii=False, indent=2))
    return bool(failures)

if __name__ == "__main__":
    raise SystemExit(main())
