#!/usr/bin/env python3
"""Regenerate Track 9 outputs and reject any scoped repository drift.

The expected output manifest is deliberately hard-coded below. Building an
allowlist from the current glob result was rejected because a newly generated
or stale file would then approve itself. Globs are used only to collect the
actual output set for comparison with that fixed manifest.

"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
OPEN_API_ROOT = REPO_ROOT / "apps/open-trading-api"

# Repository-relative, file-level allowlist. Do not replace with directory
# paths, wildcard pathspecs, or values discovered from the working tree.
EXPECTED_GENERATED_PATHS = (
    "apps/open-trading-api/contracts/generated/intraday-evidence-policy-v1.json",
    "apps/open-trading-api/core-engine-rust/src/generated_intraday_bundle.rs",

    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/client-core.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/primitives.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-ds-theme.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/algorithmGraph.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/algorithmGraph.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/builder-shared.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/builder-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/constants.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/file-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/fixtures/scope-counterexample.yaml",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/movingAverageValidation.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/movingAverageValidation.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/param-ref-cases.json",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/param-reference-fixture.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/param-reference.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/resolveParamRef.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/riskValidation.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/riskValidation.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/runtimeSupport.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/runtimeSupport.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/seriesTargetScope.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/strategy-timeframes.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlDocument.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlImporter.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlImporter.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlNormalization.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlSerializer.test.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlSerializer.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/ui/icons.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/desk-format.ts",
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

    print(
        "Validated contract schemas: domestic-session-contract.json, "
        "us-session-contract.json"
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
        OPEN_API_ROOT / "contracts/generated/intraday-evidence-policy-v1.json",
        OPEN_API_ROOT / "core-engine-rust/src/generated_intraday_bundle.rs",

    )
    for path in single_outputs:
        if path.is_file():
            actual.add(path.relative_to(REPO_ROOT).as_posix())

    for directory, pattern in (("contracts/generated","intraday-evidence-*"),("core-engine-rust/src","generated_intraday*")):
        for path in (OPEN_API_ROOT/directory).glob(pattern):
            if path.is_file(): actual.add(path.relative_to(REPO_ROOT).as_posix())

    # P1: gateway quote handlers are no longer generated; a reappearing file is
    # still collected so it fails the explicit manifest as unexpected.
    handlers = OPEN_API_ROOT / "api-gateway-go/handlers"
    for path in handlers.glob("generated_*.go"):
        if path.is_file():
            actual.add(path.relative_to(REPO_ROOT).as_posix())

    generated_trees = (
        OPEN_API_ROOT / "backtester/frontend/src/generated/frontend-shared",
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
    run("N16 schema and content binding bundle", sys.executable, "tools/codegen/gen_intraday_evidence_bundle.py")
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
