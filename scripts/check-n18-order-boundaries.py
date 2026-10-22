#!/usr/bin/env python3
"""N18 order-signal negative gate (P1, 2026-10-22; Claude).

The candle/backtest project sends no orders. P1 deleted the WTS order path
(order-guard-go, gateway n18_supervised/Kiwoom/Toss, coordinator order and
account TRs, temporary order policy). This gate keeps the result:

* every tracked/new source file with an executable extension is searched for
  order signals; a match is allowed only at an exact reviewed path below whose
  occurrence is non-sending (a rejection/absence test, a vendored KIS sample,
  or a library that the runtime never wires);
* an exception whose file is gone or no longer matches is stale and fails, so
  the list can only shrink with the code ("검사 대상이 아직 존재하는가");
* the deleted order artifacts (order-guard module, order policy contract and
  its image copies, go.mod bindings) must stay absent;
* the coordinator caller secret stays with its two owners.

The gate fails closed: any unreviewed match is a failure. Runtime transport
rejection is proven by the coordinator/gateway Go tests, not by this grep.
"""
import json
import re
import subprocess
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
BASE = "apps/open-trading-api/"
EXTENSIONS = {".go", ".rs", ".py", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".sh", ".bash"}
SIGNAL = re.compile(
    r"submit_order\(|submit_cancel\(|submit_raw_post\(|PrepareSupervised|SubmitSupervised|n18_supervised"
    r"|/stock/order|/overseas-stock/order|/api/dostk/ordr|/api/v1/orders|/uapi/domestic-stock/v1/trading/order-"
    r"|CSPAT00[678]01|COSAT003[01]1|orderguard|order-guard-go"
    # P1-F1: KIS domestic/overseas order paths and broker account TRs/paths.
    r"|/uapi/(?:domestic|overseas)-stock/v1/trading/(?:order|daytime-order)"
    r"|/trading/inquire-(?:present-)?balance|TTTC8434R|TTTS3012R|CTRP6504R"
    r"|/stock/accno|/overseas-stock/accno|CSPAQ12200|COSAQ00102|COSOQ00201|COSOQ02701|[\"']t042[45][\"']"
)

# Exact reviewed paths only. No directory or glob grants an exception.
EXCEPTIONS = {
    "absence_or_reject_test": ("Tests that name an order signal only to prove it is rejected or absent", [
        BASE + "api-gateway-go/kis/client_test.go",
        BASE + "api-gateway-go/kis/halt_status_test.go",
        BASE + "ls-coordinator/candle_startup_test.go",
        BASE + "ls-coordinator/coordinator_test.go",
        BASE + "ls-coordinator/egress_test.go",
        BASE + "ls-coordinator/halt1_test.go",
        BASE + "ls-coordinator/key_pool_test.go",
        "tests/architecture/candle_startup_contracts.py",
        "tests/architecture/healthcheck_contracts.py",
        "tests/architecture/kis_minimization_contracts.py",
    ]),
    "excluded_library": ("Backtester/strategy-builder library code never wired to a runtime sender; attaching it needs new gate intake", [
        BASE + "backtester/kis_backtest/client.py",
        BASE + "backtester/kis_backtest/providers/base.py",
        BASE + "backtester/kis_backtest/providers/kis/brokerage.py",
        BASE + "backtester/kis_backtest/providers/kis/constants.py",
        # P3 deletes strategy_builder/; remove these four lines with it.
        BASE + "strategy_builder/core/order_executor.py",
        BASE + "strategy_builder/core/data_fetcher.py",
        BASE + "strategy_builder/frontend/src/components/markets/shared/overseas-market-utils.ts",
        BASE + "strategy_builder/frontend/src/components/markets/shared/us-session.test.ts",
    ]),
    "excluded_sample": ("Vendored KIS examples and legacy samples (N18 §3-5 direct sample exclusion)", [
        BASE + "legacy/rest/kis_api.py",
        BASE + "legacy/Sample01/kis_domstk.py",
        BASE + "examples_user/domestic_stock/domestic_stock_functions.py",
        BASE + "examples_llm/domestic_stock/order_cash/order_cash.py",
        BASE + "examples_llm/domestic_stock/order_credit/order_credit.py",
        BASE + "examples_llm/domestic_stock/order_rvsecncl/order_rvsecncl.py",
        BASE + "examples_llm/domestic_stock/order_resv/order_resv.py",
        BASE + "examples_llm/domestic_stock/order_resv_rvsecncl/order_resv_rvsecncl.py",
        BASE + "examples_llm/domestic_stock/order_resv_ccnl/order_resv_ccnl.py",
        # P1-F1: vendored samples matched by the KIS order-path/account signals.
        BASE + "examples_llm/domestic_bond/inquire_balance/inquire_balance.py",
        BASE + "examples_llm/domestic_futureoption/inquire_balance/inquire_balance.py",
        BASE + "examples_llm/domestic_futureoption/inquire_balance_settlement_pl/inquire_balance_settlement_pl.py",
        BASE + "examples_llm/domestic_futureoption/inquire_balance_valuation_pl/inquire_balance_valuation_pl.py",
        BASE + "examples_llm/domestic_stock/inquire_balance/inquire_balance.py",
        BASE + "examples_llm/domestic_stock/inquire_balance_rlz_pl/inquire_balance_rlz_pl.py",
        BASE + "examples_llm/overseas_stock/daytime_order/daytime_order.py",
        BASE + "examples_llm/overseas_stock/daytime_order_rvsecncl/daytime_order_rvsecncl.py",
        BASE + "examples_llm/overseas_stock/inquire_balance/inquire_balance.py",
        BASE + "examples_llm/overseas_stock/inquire_present_balance/inquire_present_balance.py",
        BASE + "examples_llm/overseas_stock/order/order.py",
        BASE + "examples_llm/overseas_stock/order_resv/order_resv.py",
        BASE + "examples_llm/overseas_stock/order_resv_ccnl/order_resv_ccnl.py",
        BASE + "examples_llm/overseas_stock/order_resv_list/order_resv_list.py",
        BASE + "examples_llm/overseas_stock/order_rvsecncl/order_rvsecncl.py",
        BASE + "examples_user/domestic_bond/domestic_bond_functions.py",
        BASE + "examples_user/domestic_futureoption/domestic_futureoption_functions.py",
        BASE + "examples_user/overseas_stock/overseas_stock_functions.py",
        BASE + "legacy/Sample01/kis_ovrseastk.py",
    ]),
    "codegen_mapping": ("OpenAPI generator category-to-prefix table; emits documentation only", [
        BASE + "tools/codegen/gen_openapi.py",
    ]),
    "gate_itself": ("This gate's own pattern", [
        "scripts/check-n18-order-boundaries.py",
    ]),
}
# Deleted by P1; their reappearance is a failure.
ABSENT_PATHS = [
    BASE + "order-guard-go",
    BASE + "contracts/temporary-order-policy.json",
    BASE + "api-gateway-go/ls/n18_supervised.go",
    BASE + "api-gateway-go/kiwoom",
    BASE + "api-gateway-go/toss",
]
# The gateway's coordinator caller secret stays with its verifier and caller.
COORDINATOR_AUTH_OWNERS = {"ls-coordinator", "api-gateway"}


def main() -> int:
    allowed = {}
    for category, (purpose, paths) in EXCEPTIONS.items():
        for path in paths:
            assert path not in allowed and "*" not in path
            allowed[path] = {"category": category, "purpose": purpose}
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT).decode().split("\0")
    found, failures = [], []
    checked = 0
    matched = set()
    for relative in sorted(set(tracked)):
        path = ROOT / relative
        if path.suffix not in EXTENSIONS or not path.is_file():
            continue
        checked += 1
        if SIGNAL.search(path.read_text(encoding="utf-8", errors="replace")):
            matched.add(relative)
            if relative not in allowed:
                failures.append(f"order signal outside the reviewed exceptions: {relative}")
            else:
                found.append({"path": relative, **allowed[relative]})
    for path in sorted(set(allowed) - matched):
        failures.append(f"stale exception (file gone or no longer matches): {path}")
    if checked == 0:
        failures.append("no source files searched")
    for path in ABSENT_PATHS:
        if (ROOT / path).exists():
            failures.append(f"deleted order artifact reappeared: {path}")
    for dockerfile in sorted((ROOT / BASE).glob("*/Dockerfile")):
        if "temporary-order-policy" in dockerfile.read_text() or "order-guard" in dockerfile.read_text():
            failures.append(f"order artifact packaged by {dockerfile.relative_to(ROOT)}")
    for module in ["api-gateway-go", "ls-coordinator"]:
        if "order-guard-go" in (ROOT / BASE / module / "go.mod").read_text():
            failures.append(f"order-guard module bound again: {module}")
    compose = yaml.safe_load((ROOT / "docker-compose.yml").read_text())
    services = compose["services"]
    holders = {name for name, service in services.items() if "ls_coordinator_api_gateway" in (service.get("secrets") or [])}
    for name in sorted(holders - COORDINATOR_AUTH_OWNERS):
        failures.append(f"gateway coordinator secret escaped its owner: {name}")
    for name in sorted(COORDINATOR_AUTH_OWNERS - holders):
        failures.append(f"gateway coordinator secret missing from its owner: {name}")
    print(json.dumps({"source_files_searched": checked, "matches": found, "failures": failures}, ensure_ascii=False, indent=2))
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
