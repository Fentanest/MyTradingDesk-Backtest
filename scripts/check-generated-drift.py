#!/usr/bin/env python3
"""Regenerate Track 9 outputs and reject any scoped repository drift.

The expected output manifest is deliberately hard-coded below. Building an
allowlist from the current glob result was rejected because a newly generated
or stale file would then approve itself. Globs are used only to collect the
actual output set for comparison with that fixed manifest.

"""

from __future__ import annotations

import re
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
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/common-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/n7s9-lrh-core.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/operator-ops.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/symbol-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/workspace-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/cache/session-cache.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/gateway-landing.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/primitives.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/strategy-flow-editor.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tailwind-bridge.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-ds-theme.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-focus-trap.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-listbox-navigation.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-mounted.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-outside-click.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-page-visibility.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-visible-polling.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/nav/GlobalNavRail.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/nav/services.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/algorithmGraph.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/api-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/builder-shared.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/builder-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/condition-group.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/condition-metadata.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/constants.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/file-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/fixtures/scope-counterexample.yaml",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/importError.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/movingAverageValidation.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/param-ref-cases.json",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/param-reference-fixture.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/paramLabels.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/resolveParamRef.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/riskValidation.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/runtimeSupport.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/strategy-timeframes.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlImporter.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlNormalization.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy/yamlSerializer.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/BooleanBracketGroup.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/IngredientsTray.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/StandingProtectionBar.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/StrategyFlowEditor.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/TokenConditionComposer.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/boolean-brackets.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/flow-model.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/risk-sizing-helpers.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/token-composer.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/strategy-editor/types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/ui/icons.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/abort-signal.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/desk-format.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/korean-particles.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/listener-hub.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/market-sessions.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/runtime-guards.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/safe-crypto.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/service-links.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/technical-indicators.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/utils/zoned-time.ts",
)

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.generated_drift import (  # noqa: E402
    ContractError,
    require,
    require_boolean,
    require_integer,
    require_list,
    require_object,
    require_string,
    validate_boundary_window as _validate_boundary_window,
    validate_us_minute_daytime_inclusion_contract as _validate_us_minute_daytime_inclusion_contract,
    validate_us_minute_parity_contract as _validate_us_minute_parity_contract,
    validate_us_minute_sibling_contracts as _validate_us_minute_sibling_contracts,
    validate_window,
    run as _run,
    collect_actual_outputs as _collect_actual_outputs,
    validate_output_manifest as _validate_output_manifest,
    require_tools as _require_tools,
    snapshot_worktree as _snapshot_worktree,
    restore_worktree as _restore_worktree,
    regeneration_drift as _regeneration_drift,
    load_contract as _load_contract,
)


def load_contract(name: str) -> dict[str, Any]:
    return _load_contract(name, OPEN_API_ROOT, REPO_ROOT)

def validate_us_minute_sibling_contracts() -> None:
    _validate_us_minute_sibling_contracts(OPEN_API_ROOT, REPO_ROOT)


def validate_us_minute_parity_contract() -> None:
    _validate_us_minute_parity_contract(OPEN_API_ROOT, REPO_ROOT)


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
        _validate_boundary_window(value, where, label_keys, boundaries)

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

    # 브로커 주문창은 시장 세션과 **다른 축**이라 별도 형제 계약 파일이 정본이다.
    # (kis-us-reservation-contract.json 과 같은 패턴.)
    broker = load_contract("us-broker-order-window-contract.json")
    require_integer(broker.get("version"), "broker.version")
    require(broker["version"] == 1, "broker.version: 1이어야 합니다")
    require_string(broker.get("timezone"), "broker.timezone")
    require(broker["timezone"] == "America/New_York", "broker.timezone: America/New_York")
    require(
        broker.get("extends") == "us-session-contract.json",
        "broker.extends: us-session-contract.json",
    )
    broker_windows = require_object(
        broker.get("broker_order_windows"), "broker.broker_order_windows"
    )
    require(
        set(broker_windows) == {"kiwoom", "kis", "toss", "ls"},
        "broker.broker_order_windows: kiwoom/kis/toss/ls 네 브로커여야 합니다",
    )
    policy_keys = {
        "source",
        "daytime_enabled",
        "daytime_start_et_min",
        "daytime_start_kst_min",
        "daytime_end_et_min",
        "premarket_enabled",
        "regular_enabled",
        "after_enabled",
        "after_end_et_min",
        "after_end_kst_min",
        "order_date_rollover",
    }
    nullable_minutes = (
        "daytime_start_et_min",
        "daytime_start_kst_min",
        "daytime_end_et_min",
        "after_end_et_min",
        "after_end_kst_min",
    )
    for provider, value in broker_windows.items():
        where = f"broker.broker_order_windows.{provider}"
        policy = require_object(value, where)
        require(set(policy) == policy_keys, f"{where}: 필드 집합이 계약과 다릅니다")
        require_string(policy.get("source"), f"{where}.source")
        for key in ("daytime_enabled", "premarket_enabled", "regular_enabled", "after_enabled"):
            require_boolean(policy.get(key), f"{where}.{key}")
        for key in nullable_minutes:
            minute = policy.get(key)
            require(
                minute is None
                or (isinstance(minute, int) and not isinstance(minute, bool) and 0 <= minute < 1_440),
                f"{where}.{key}: null 또는 0~1439 분이어야 합니다",
            )
        if policy["daytime_enabled"]:
            require(
                isinstance(policy.get("daytime_start_et_min"), int)
                and isinstance(policy.get("daytime_end_et_min"), int),
                f"{where}: daytime_enabled 면 시작·종료가 필요합니다",
            )
        else:
            require(
                policy.get("daytime_start_et_min") is None
                and policy.get("daytime_end_et_min") is None,
                f"{where}: daytime 미지원이면 시작·종료는 null 이어야 합니다",
            )
        rollover = require_object(policy.get("order_date_rollover"), f"{where}.order_date_rollover")
        require(
            set(rollover)
            == {
                "mode",
                "rollover_et_min",
                "effective_from",
                "legacy_mode",
                "legacy_rollover_et_min",
            },
            f"{where}.order_date_rollover: 필드 집합이 계약과 다릅니다",
        )
        require(
            rollover.get("mode") in ("et_minute", "et_date"),
            f"{where}.order_date_rollover.mode: et_minute|et_date",
        )
        if rollover["mode"] == "et_minute":
            minute = rollover.get("rollover_et_min")
            require(
                isinstance(minute, int) and not isinstance(minute, bool) and 0 <= minute < 1_440,
                f"{where}.order_date_rollover.rollover_et_min: 0~1439 분이어야 합니다",
            )
        else:
            require(
                rollover.get("rollover_et_min") is None,
                f"{where}.order_date_rollover.rollover_et_min: et_date 면 null",
            )
        effective_from = rollover.get("effective_from")
        legacy_mode = rollover.get("legacy_mode")
        legacy_minute = rollover.get("legacy_rollover_et_min")
        if effective_from is None:
            require(
                legacy_mode is None and legacy_minute is None,
                f"{where}.order_date_rollover: effective_from 이 null 이면 legacy_* 도 null",
            )
        else:
            require(
                isinstance(effective_from, str)
                and re.fullmatch(r"\d{4}-\d{2}-\d{2}", effective_from) is not None,
                f"{where}.order_date_rollover.effective_from: YYYY-MM-DD 문자열이어야 합니다",
            )
            require(
                legacy_mode in ("et_minute", "et_date"),
                f"{where}.order_date_rollover.legacy_mode: et_minute|et_date",
            )
            if legacy_mode == "et_minute":
                require(
                    isinstance(legacy_minute, int)
                    and not isinstance(legacy_minute, bool)
                    and 0 <= legacy_minute < 1_440,
                    f"{where}.order_date_rollover.legacy_rollover_et_min: 0~1439 분이어야 합니다",
                )
            else:
                require(
                    legacy_minute is None,
                    f"{where}.order_date_rollover.legacy_rollover_et_min: et_date 면 null",
                )
    for index, value in enumerate(
        require_list(broker.get("broker_order_cases"), "broker.broker_order_cases")
    ):
        where = f"broker.broker_order_cases[{index}]"
        case = require_object(value, where)
        for key in ("why", "provider", "instant", "phase", "order_date"):
            require_string(case.get(key), f"{where}.{key}")
        require_boolean(case.get("open"), f"{where}.open")
        require(case["provider"] in broker_windows, f"{where}.provider: 미등록 브로커")
        require(
            case["phase"] in ("closed", "daytime", "premarket", "regular", "after"),
            f"{where}.phase: 알 수 없는 세션 코드",
        )
        require(
            len(case["instant"]) >= 20 and case["instant"][10] == "T",
            f"{where}.instant: RFC3339 시각이어야 합니다",
        )



    settlement = load_contract("us-daily-settlement-contract.json")
    require_integer(settlement.get("version"), "settlement.version")
    require(settlement["version"] == 1, "settlement.version: 1이어야 합니다")
    require(settlement.get("timezone") == "America/New_York", "settlement.timezone")
    require(
        settlement.get("extends") == "us-session-contract.json",
        "settlement.extends: us-session-contract.json",
    )
    require(settlement.get("provider") == "LS", "settlement.provider: LS")
    require(settlement.get("tr") == "g3204", "settlement.tr: g3204")
    require(settlement.get("market") == "us", "settlement.market: us")
    require(settlement.get("asset_class") == "equity", "settlement.asset_class: equity")
    require(
        settlement.get("periods") == ["D", "W", "M", "Y"],
        "settlement.periods: [D, W, M, Y]",
    )
    storage = require_object(
        settlement.get("us_equity_daily_storage_settlement"),
        "settlement.us_equity_daily_storage_settlement",
    )
    require(
        storage.get("mode") == "next_weekday_et_hhmm",
        "settlement.mode: next_weekday_et_hhmm",
    )
    require(storage.get("hour") == 9, "settlement.hour: 9")
    require(storage.get("minute") == 30, "settlement.minute: 30")
    require(storage.get("et_minute_of_day") == 570, "settlement.et_minute_of_day: 570")
    require(storage.get("et_wall_clock") == "09:30:00", "settlement.et_wall_clock: 09:30:00")
    require(
        storage.get("calendar_independent") is True,
        "settlement.calendar_independent: true",
    )
    recovery = require_object(
        storage.get("holiday_unsettled_recovery"),
        "settlement.holiday_unsettled_recovery",
    )
    for key in ("bt", "wts"):
        require_string(recovery.get(key), f"settlement.holiday_unsettled_recovery.{key}")
    cases = require_list(settlement.get("cases"), "settlement.cases")
    require(bool(cases), "settlement.cases: 비어 있지 않은 리스트여야 합니다")
    for index, value in enumerate(cases):
        where = f"settlement.cases[{index}]"
        case = require_object(value, where)
        for key in (
            "id",
            "bar_date",
            "bucket_end",
            "settled_at_et",
            "received_at_et",
        ):
            require_string(case.get(key), f"{where}.{key}")
        require(case["period"] in ("D", "W", "M", "Y"), f"{where}.period")
        require_boolean(case.get("settled"), f"{where}.settled")
        for key in ("settled_at_ts", "received_at_ts"):
            require_integer(case.get(key), f"{where}.{key}")
        for key in ("bar_date", "bucket_end"):
            require(
                re.fullmatch(r"\d{4}-\d{2}-\d{2}", case[key]) is not None,
                f"{where}.{key}: YYYY-MM-DD 문자열이어야 합니다",
            )
        require(
            case["settled"] == (case["received_at_ts"] >= case["settled_at_ts"]),
            f"{where}.settled: received_at_ts >= settled_at_ts 와 일치해야 합니다",
        )

    print(
        "Validated contract schemas: domestic-session-contract.json, "
        "us-session-contract.json, us-daily-settlement-contract.json"
    )

def run(label: str, *command: str, cwd: Path = OPEN_API_ROOT, quiet: bool = False) -> None:
    _run(label, *command, cwd=cwd, quiet=quiet)


SINGLE_OUTPUTS = (
    OPEN_API_ROOT / "contracts/generated/intraday-evidence-policy-v1.json",
    OPEN_API_ROOT / "core-engine-rust/src/generated_intraday_bundle.rs",
)

DIRECTORY_PATTERNS = (
    ("contracts/generated", "intraday-evidence-*"),
    ("core-engine-rust/src", "generated_intraday*"),
    ("api-gateway-go/handlers", "generated_*.go"),
)

OUTPUT_TREES = (
    OPEN_API_ROOT / "backtester/frontend/src/generated/frontend-shared",
)


def collect_actual_outputs() -> set[str]:
    return _collect_actual_outputs(
        REPO_ROOT, OPEN_API_ROOT, SINGLE_OUTPUTS, DIRECTORY_PATTERNS, OUTPUT_TREES
    )


def validate_output_manifest() -> None:
    _validate_output_manifest(EXPECTED_GENERATED_PATHS, collect_actual_outputs())


def require_tools() -> None:
    _require_tools()


def snapshot_worktree(paths, root: Path = REPO_ROOT):
    return _snapshot_worktree(paths, root)


def restore_worktree(snapshot, root: Path = REPO_ROOT) -> None:
    _restore_worktree(snapshot, root)


def regeneration_drift(snapshot, root: Path = REPO_ROOT) -> list[str]:
    return _regeneration_drift(snapshot, root)


def regenerate() -> None:
    run("N16 schema and content binding bundle", sys.executable, "tools/codegen/gen_intraday_evidence_bundle.py")
    run("Frontend shared mirrors", "node", "scripts/sync-frontend-shared.mjs")

def main() -> int:
    # regenerate() overwrites these files. Snapshot first and always restore in
    # finally so a drift run never consumes an uncommitted worktree edit.
    before = snapshot_worktree(EXPECTED_GENERATED_PATHS)
    drift: list[str] = []
    try:
        require_tools()
        validate_contracts()
        validate_us_minute_sibling_contracts()
        run(
            "Strategy schema mirror drift",
            sys.executable,
            "scripts/sync-strategy-schema.py",
            "--check",
            cwd=REPO_ROOT,
        )
        regenerate()
        validate_output_manifest()
        drift = regeneration_drift(before)
        if drift:
            print(
                "생성물 재생성 결과가 작업트리와 다릅니다(드리프트). "
                "작업트리 수정본은 덮어쓰지 않고 복원합니다:",
                file=sys.stderr,
            )
            for path in drift:
                print(f"  {path}", file=sys.stderr)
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
        if drift:
            return 1
    except (ContractError, OSError) as exc:
        print(f"생성물 계약 검사 실패: {exc}", file=sys.stderr)
        return 1
    except subprocess.CalledProcessError as exc:
        print(f"생성물 계약 명령 실패(exit {exc.returncode}): {' '.join(exc.cmd)}", file=sys.stderr)
        return exc.returncode or 1
    finally:
        restore_worktree(before)

    print("\n✅ Track 9 generated drift: explicit allowlist diff 0")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
