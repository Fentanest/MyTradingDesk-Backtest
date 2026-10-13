#!/usr/bin/env python3
"""Regenerate Track 9 outputs and reject any scoped repository drift.

The expected output manifest is deliberately hard-coded below. Building an
allowlist from the current glob result was rejected because a newly generated
or stale file would then approve itself. Globs are used only to collect the
actual output set for comparison with that fixed manifest.

The deleted nested OpenAPI artifact has no tracked baseline. It is generated
twice under ``apps/open-trading-api/.pytest_cache`` and compared byte-for-byte;
creating ``apps/open-trading-api/docs/openapi.yaml`` remains a failure.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
OPEN_API_ROOT = REPO_ROOT / "apps/open-trading-api"
DEFAULT_OPENAPI_OUTPUT = OPEN_API_ROOT / "docs/openapi.yaml"

GO_GENERATION_SPECS = (
    ("domestic_stock", "quote"),
    ("overseas_stock", "quote"),
    ("domestic_bond", "quote"),
    ("domestic_futureoption", "quote"),
    ("overseas_futureoption", "quote"),
    ("elw", "quote"),
    ("etfetn", "quote"),
)

# Repository-relative, file-level allowlist. Do not replace with directory
# paths, wildcard pathspecs, or values discovered from the working tree.
EXPECTED_GENERATED_PATHS = (
    "apps/open-trading-api/strategy_builder/frontend/src/generated/domestic-session-contract.json",
    "apps/open-trading-api/contracts/generated/intraday-evidence-policy-v1.json",
    "apps/open-trading-api/core-engine-rust/src/generated_intraday_bundle.rs",
    "apps/open-trading-api/api-gateway-go/intraday/generated_bundle.go",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/intraday-evidence/intraday-evidence-v1.schema.json",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/intraday-evidence/us-session-contract.json",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/intraday-evidence/policy-v1.json",

    "apps/open-trading-api/tr_registry.json",
    "apps/open-trading-api/api-gateway-go/handlers/generated_domestic_bond_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_domestic_futureoption_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_domestic_stock_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_elw_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_etfetn_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_overseas_futureoption_quote.go",
    "apps/open-trading-api/api-gateway-go/handlers/generated_overseas_stock_quote.go",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/base.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/domesticBondQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/domesticFutureoptionQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/domesticStockQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/elwQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/etfetnQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/index.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/overseasFutureoptionQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/lib/api/generated/overseasStockQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/base.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/domesticBondQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/domesticFutureoptionQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/domesticStockQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/elwQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/etfetnQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/index.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/overseasFutureoptionQuote.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/lib/api/generated/overseasStockQuote.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/client-core.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/cache/session-cache.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/primitives.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-ds-theme.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/nav/GlobalNavRail.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/nav/ServiceSwitcher.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/nav/services.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/types/builder-shared.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/ui/icons.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/desk-format.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/technical-indicators.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/api/client-core.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/cache/session-cache.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/design/primitives.css",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/design/tokens.css",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/design/tokens.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/hooks/use-ds-theme.tsx",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/nav/GlobalNavRail.tsx",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/nav/ServiceSwitcher.tsx",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/nav/services.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/types/builder-shared.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/ui/icons.tsx",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/utils/desk-format.ts",
    "apps/open-trading-api/strategy_builder/frontend/src/generated/frontend-shared/utils/technical-indicators.ts",
)

class ContractError(RuntimeError):
    """A checked-in contract is absent or structurally invalid."""

def require(condition: bool, message: str) -> None:
    if not condition:
        raise ContractError(message)

def require_object(value: Any, where: str) -> dict[str, Any]:
    require(isinstance(value, dict), f"{where}: object여야 합니다")
    return value

def require_list(value: Any, where: str) -> list[Any]:
    require(isinstance(value, list) and value, f"{where}: 비어 있지 않은 array여야 합니다")
    return value

def require_string(value: Any, where: str) -> None:
    require(isinstance(value, str) and bool(value.strip()), f"{where}: 비어 있지 않은 string이어야 합니다")

def require_integer(value: Any, where: str) -> None:
    require(isinstance(value, int) and not isinstance(value, bool), f"{where}: integer여야 합니다")

def require_boolean(value: Any, where: str) -> None:
    require(isinstance(value, bool), f"{where}: boolean이어야 합니다")

def load_contract(name: str) -> dict[str, Any]:
    path = OPEN_API_ROOT / "contracts" / name
    require(path.is_file(), f"필수 계약 파일이 없습니다: {path.relative_to(REPO_ROOT)}")
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ContractError(f"{path.relative_to(REPO_ROOT)}: 유효한 JSON이 아닙니다: {exc}") from exc
    return require_object(payload, name)

def validate_window(
    value: Any,
    where: str,
    *,
    start_key: str,
    end_key: str,
    upper_bound: int,
    label_keys: tuple[str, ...],
) -> None:
    window = require_object(value, where)
    for key in label_keys:
        require_string(window.get(key), f"{where}.{key}")
    require_integer(window.get(start_key), f"{where}.{start_key}")
    require_integer(window.get(end_key), f"{where}.{end_key}")
    start = window[start_key]
    end = window[end_key]
    require(0 <= start < end <= upper_bound, f"{where}: 시간 범위가 유효하지 않습니다")

def validate_contracts() -> None:
    domestic = load_contract("domestic-session-contract.json")
    require_integer(domestic.get("version"), "domestic.version")
    require(domestic["version"] == 3, "domestic.version: effective selector v3여야 합니다")
    require_string(domestic.get("timezone"), "domestic.timezone")
    boundaries = require_object(domestic.get("boundaries"), "domestic.boundaries")
    require(bool(boundaries), "domestic.boundaries: 비어 있으면 안 됩니다")
    for name, second in boundaries.items():
        require_string(name, "domestic.boundaries key")
        require_integer(second, f"domestic.boundaries.{name}")
        require(0 <= second <= 86_400, f"domestic.boundaries.{name}: 하루 범위를 벗어났습니다")

    required_boundary_probes = require_list(
        domestic.get("required_boundary_probes"), "domestic.required_boundary_probes"
    )
    require(
        required_boundary_probes
        == [
            "nxt_main_open",
            "nxt_close_restriction_open",
            "nxt_after_order_open",
            "nxt_after_execution_open",
            "krx_after_open",
            "krx_after_close",
        ],
        "domestic.required_boundary_probes: 공통 및 KRX 애프터 경계 순서여야 합니다",
    )

    selector = require_object(domestic.get("effective_selector"), "domestic.effective_selector")
    require(selector.get("field") == "market_trading_date", "domestic selector field")
    require(selector.get("timezone") == "Asia/Seoul", "domestic selector timezone")
    rules = require_list(selector.get("rules"), "domestic.effective_selector.rules")
    require(len(rules) == 1, "domestic selector must have one cutover")
    require(require_object(rules[0], "domestic selector rule").get("effective_from") == "2026-09-14", "domestic effective date")

    def validate_boundary_window(value: Any, where: str, label_keys: tuple[str, ...]) -> None:
        window = require_object(value, where)
        for key in label_keys:
            require_string(window.get(key), f"{where}.{key}")
        require_string(window.get("start_boundary"), f"{where}.start_boundary")
        require_string(window.get("end_boundary"), f"{where}.end_boundary")
        start_name = window["start_boundary"]
        end_name = window["end_boundary"]
        require(start_name in boundaries, f"{where}: 없는 시작 경계 {start_name!r}")
        require(end_name in boundaries, f"{where}: 없는 종료 경계 {end_name!r}")
        require(boundaries[start_name] < boundaries[end_name], f"{where}: 시간 범위가 유효하지 않습니다")
        require(
            "start_second" not in window and "end_second" not in window,
            f"{where}: 숫자 시간 복제를 금지합니다",
        )

    official = require_object(domestic.get("official_windows"), "domestic.official_windows")
    for venue in ("krx", "nxt"):
        for index, window in enumerate(
            require_list(official.get(venue), f"domestic.official_windows.{venue}")
        ):
            validate_boundary_window(
                window,
                f"domestic.official_windows.{venue}[{index}]",
                ("code", "activity"),
            )

    projections = require_object(domestic.get("projections"), "domestic.projections")
    venues = require_object(
        projections.get("venue_phase_windows"), "domestic.projections.venue_phase_windows"
    )
    for venue in ("krx", "nxt"):
        for index, window in enumerate(
            require_list(venues.get(venue), f"domestic.projections.venue_phase_windows.{venue}")
        ):
            validate_boundary_window(
                window,
                f"domestic.projections.venue_phase_windows.{venue}[{index}]",
                ("phase",),
            )
    validate_boundary_window(
        projections.get("krx_pre_offhours_window"),
        "domestic.projections.krx_pre_offhours_window",
        (),
    )
    for index, value in enumerate(
        require_list(projections.get("desk_windows"), "domestic.projections.desk_windows")
    ):
        validate_boundary_window(
            value,
            f"domestic.projections.desk_windows[{index}]",
            ("code", "label"),
        )
        window = require_object(value, f"domestic.projections.desk_windows[{index}]")
        for key in (
            "regular_open",
            "nxt_open",
            "single_price",
            "tradeable",
            "order_entry_only",
            "execution_open",
        ):
            require_boolean(window.get(key), f"domestic.projections.desk_windows[{index}].{key}")

    us = load_contract("us-session-contract.json")
    require_integer(us.get("version"), "us.version")
    require_string(us.get("timezone"), "us.timezone")
    for index, window in enumerate(require_list(us.get("windows"), "us.windows")):
        validate_window(
            window,
            f"us.windows[{index}]",
            start_key="start_min",
            end_key="end_min",
            upper_bound=1_440,
            label_keys=("code", "label"),
        )
    for index, value in enumerate(require_list(us.get("cases"), "us.cases")):
        case = require_object(value, f"us.cases[{index}]")
        for key in ("why", "instant", "et", "code", "trading_date"):
            require_string(case.get(key), f"us.cases[{index}].{key}")
        require_boolean(case.get("open"), f"us.cases[{index}].open")

    market = load_contract("ls-market-event-contract.json")
    require_integer(market.get("version"), "market.version")
    redis = require_object(market.get("redis"), "market.redis")
    for key in (
        "trade_channel_pattern",
        "subscription_status_channel",
        "subscription_status_key_pattern",
    ):
        require_string(redis.get(key), f"market.redis.{key}")
    require(
        "{symbol}" in redis["trade_channel_pattern"],
        "market.redis.trade_channel_pattern: {symbol} 필요",
    )
    require(
        all(
            token in redis["subscription_status_key_pattern"]
            for token in ("{tr_cd}", "{symbol}")
        ),
        "market.redis.subscription_status_key_pattern: {tr_cd}/{symbol} 필요",
    )
    events = require_object(market.get("events"), "market.events")
    for name, kind, symbol_field in (
        ("trade", "trade", "shcode"),
        ("subscription_ack", "subscription_ack", "symbol"),
        ("subscription_reject", "subscription_reject", "symbol"),
    ):
        event = require_object(events.get(name), f"market.events.{name}")
        require(
            event.get("kind") == kind,
            f"market.events.{name}.kind={kind!r} 이어야 합니다",
        )
        require(
            event.get("symbol_field") == symbol_field,
            f"market.events.{name}.symbol_field={symbol_field!r} 이어야 합니다",
        )
        if name != "trade":
            required_fields = require_list(
                event.get("required_fields"), f"market.events.{name}.required_fields"
            )
            require(
                required_fields == ["tr_cd", "response_code", "observed_at"],
                f"market.events.{name}.required_fields: ACK/reject 진단 필드가 달라졌습니다",
            )
    observer = require_object(market.get("nasdaq_observer"), "market.nasdaq_observer")
    for key in ("main_manifest", "shadow_manifest", "trade_tr"):
        require_string(observer.get(key), f"market.nasdaq_observer.{key}")
    require(
        observer["trade_tr"] == "GSC", "market.nasdaq_observer.trade_tr: GSC여야 합니다"
    )
    expected = require_list(
        observer.get("expected_symbols"), "market.nasdaq_observer.expected_symbols"
    )
    require(
        expected == ["AAPL", "IBM", "NVDA", "SPY", "VOO"],
        "market.nasdaq_observer.expected_symbols: manifest 교집합 5종이어야 합니다",
    )
    terminal = require_list(
        observer.get("terminal_states"), "market.nasdaq_observer.terminal_states"
    )
    require(
        terminal == ["captured", "explicit_reject"],
        "market.nasdaq_observer.terminal_states: capture/reject만 허용합니다",
    )

    print(
        "Validated contract schemas: domestic-session-contract.json, "
        "us-session-contract.json, ls-market-event-contract.json"
    )

def run(label: str, *command: str, cwd: Path = OPEN_API_ROOT, quiet: bool = False) -> None:
    print(f"\n════ {label}", flush=True)
    subprocess.run(
        command,
        cwd=cwd,
        check=True,
        stdout=subprocess.DEVNULL if quiet else None,
    )

def collect_actual_outputs() -> set[str]:
    actual: set[str] = set()
    single_outputs = (
        OPEN_API_ROOT / "strategy_builder/frontend/src/generated/domestic-session-contract.json",
        OPEN_API_ROOT / "tr_registry.json",
        OPEN_API_ROOT / "contracts/generated/intraday-evidence-policy-v1.json",
        OPEN_API_ROOT / "core-engine-rust/src/generated_intraday_bundle.rs",
        OPEN_API_ROOT / "api-gateway-go/intraday/generated_bundle.go",

    )
    for path in single_outputs:
        if path.is_file():
            actual.add(path.relative_to(REPO_ROOT).as_posix())

    for directory, pattern in (("contracts/generated","intraday-evidence-*"),("core-engine-rust/src","generated_intraday*"),("api-gateway-go/intraday","generated_*")):
        for path in (OPEN_API_ROOT/directory).glob(pattern):
            if path.is_file(): actual.add(path.relative_to(REPO_ROOT).as_posix())

    handlers = OPEN_API_ROOT / "api-gateway-go/handlers"
    for path in handlers.glob("generated_*.go"):
        if path.is_file():
            actual.add(path.relative_to(REPO_ROOT).as_posix())

    generated_trees = (
        OPEN_API_ROOT / "strategy_builder/frontend/src/generated/intraday-evidence",
        OPEN_API_ROOT / "backtester/frontend/src/lib/api/generated",
        OPEN_API_ROOT / "strategy_builder/frontend/src/lib/api/generated",
        OPEN_API_ROOT / "backtester/frontend/src/generated/frontend-shared",
        OPEN_API_ROOT / "strategy_builder/frontend/src/generated/frontend-shared",
    )
    for tree in generated_trees:
        for path in tree.rglob("*"):
            if path.is_file():
                actual.add(path.relative_to(REPO_ROOT).as_posix())
    return actual

def validate_output_manifest() -> None:
    expected = set(EXPECTED_GENERATED_PATHS)
    require(len(expected) == len(EXPECTED_GENERATED_PATHS), "생성물 허용목록에 중복 경로가 있습니다")
    actual = collect_actual_outputs()
    missing = sorted(expected - actual)
    unexpected = sorted(actual - expected)
    if missing or unexpected:
        lines = ["생성물 명시 허용목록과 실제 파일 집합이 다릅니다."]
        lines.extend(f"  missing: {path}" for path in missing)
        lines.extend(f"  unexpected: {path}" for path in unexpected)
        raise ContractError("\n".join(lines))
    print(f"Validated explicit generated output manifest: {len(expected)} files")

def require_tools() -> None:
    for tool in ("git", "node", "gofmt", "rustfmt"):
        require(shutil.which(tool) is not None, f"필수 생성 도구를 찾을 수 없습니다: {tool}")

def regenerate() -> None:
    run("Domestic session contract mirrors", sys.executable, "tools/codegen/gen_domestic_session_contract.py")
    run("N16 schema and content binding bundle", sys.executable, "tools/codegen/gen_intraday_evidence_bundle.py")
    run(
        "TR registry",
        sys.executable,
        "tools/build_tr_registry.py",
        "--pretty",
    )
    for category, surface in GO_GENERATION_SPECS:
        run(
            f"Go handler: {category}/{surface}",
            sys.executable,
            "tools/codegen/gen_go_handler.py",
            "--category",
            category,
            "--surface",
            surface,
        )
    run("TypeScript SDK", sys.executable, "tools/codegen/gen_ts_sdk.py")

    require(not DEFAULT_OPENAPI_OUTPUT.exists(), f"삭제 유지 OpenAPI가 존재합니다: {DEFAULT_OPENAPI_OUTPUT}")
    cache_dir = OPEN_API_ROOT / ".pytest_cache"
    cache_dir.mkdir(parents=True, exist_ok=True)
    phase2_output = cache_dir / "phase2-openapi.yaml"
    with tempfile.TemporaryDirectory(prefix="track9-openapi.", dir=cache_dir) as temporary:
        comparison_output = Path(temporary) / "openapi.yaml"
        run(
            "OpenAPI temporary output",
            sys.executable,
            "tools/codegen/gen_openapi.py",
            "--output",
            str(phase2_output),
        )
        run(
            "OpenAPI deterministic comparison",
            sys.executable,
            "tools/codegen/gen_openapi.py",
            "--output",
            str(comparison_output),
        )
        require(
            phase2_output.read_bytes() == comparison_output.read_bytes(),
            "OpenAPI 임시 출력 두 건의 바이트가 다릅니다",
        )
    require(not DEFAULT_OPENAPI_OUTPUT.exists(), f"삭제 유지 OpenAPI가 재생성됐습니다: {DEFAULT_OPENAPI_OUTPUT}")
    print("Compared deterministic OpenAPI temp outputs; default output remains absent")

    run("Frontend shared mirrors", "node", "scripts/sync-frontend-shared.mjs")

def main() -> int:
    try:
        require_tools()
        validate_contracts()
        regenerate()
        validate_output_manifest()
        run(
            "Tracked generated allowlist",
            "git",
            "ls-files",
            "--error-unmatch",
            "--",
            *EXPECTED_GENERATED_PATHS,
            cwd=REPO_ROOT,
            quiet=True,
        )
        run(
            "Generated drift diff",
            "git",
            "diff",
            "--exit-code",
            "--",
            *EXPECTED_GENERATED_PATHS,
            cwd=REPO_ROOT,
        )
    except (ContractError, OSError) as exc:
        print(f"생성물 계약 검사 실패: {exc}", file=sys.stderr)
        return 1
    except subprocess.CalledProcessError as exc:
        print(f"생성물 계약 명령 실패(exit {exc.returncode}): {' '.join(exc.cmd)}", file=sys.stderr)
        return exc.returncode or 1

    print("\n✅ Track 9 generated drift: explicit allowlist diff 0")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
