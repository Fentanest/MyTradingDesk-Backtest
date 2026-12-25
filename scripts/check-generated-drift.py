#!/usr/bin/env python3
"""Regenerate Track 9 outputs and reject any scoped repository drift.

The expected output manifest is deliberately hard-coded below. Building an
allowlist from the current glob result was rejected because a newly generated
or stale file would then approve itself. Globs are used only to collect the
actual output set for comparison with that fixed manifest.

"""

from __future__ import annotations

import json
import re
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
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/common-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/n7s9-lrh-core.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/operator-ops.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/symbol-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/api/workspace-types.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/cache/session-cache.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/gateway-landing.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/primitives.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tailwind-bridge.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.css",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/design/tokens.ts",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-ds-theme.tsx",
    "apps/open-trading-api/backtester/frontend/src/generated/frontend-shared/hooks/use-focus-trap.tsx",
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

def validate_us_minute_sibling_contracts(
    v1: dict[str, Any] | None = None, sibling: dict[str, Any] | None = None
) -> None:
    """BT #106 (D528): the daytime-inclusion contract may contradict the v1
    chronological parity fixture only for order windows it explicitly supersedes."""
    v1 = load_contract("us-minute-chronological-parity-v1.json") if v1 is None else v1
    sibling = load_contract("us-minute-daytime-inclusion-contract.json") if sibling is None else sibling
    require(sibling.get("version") == 1, "daytime_inclusion.version: 1이어야 합니다")
    require(
        sibling.get("extends") == "us-session-contract.json",
        "daytime_inclusion.extends: us-session-contract.json",
    )
    modes = require_object(sibling.get("strategy_input_modes"), "daytime_inclusion.strategy_input_modes")
    for window, mode in modes.items():
        mode = require_object(mode, f"daytime_inclusion.strategy_input_modes.{window}")
        require_string(mode.get("input_mode"), f"daytime_inclusion.strategy_input_modes.{window}.input_mode")
        require_boolean(mode.get("daytime_included"), f"daytime_inclusion.strategy_input_modes.{window}.daytime_included")
        require_integer(mode.get("minutes_per_day"), f"daytime_inclusion.strategy_input_modes.{window}.minutes_per_day")
    supersedes = require_object(sibling.get("supersedes"), "daytime_inclusion.supersedes")
    require(
        supersedes.get("file") == "us-minute-chronological-parity-v1.json",
        "daytime_inclusion.supersedes.file: us-minute-chronological-parity-v1.json이어야 합니다",
    )
    superseded = set(require_list(supersedes.get("order_windows"), "daytime_inclusion.supersedes.order_windows"))
    require_string(supersedes.get("decision"), "daytime_inclusion.supersedes.decision")
    # v1 fixtures only ever described pre/regular/after input (daytime excluded).
    v1_windows = {window for window in require_list(v1.get("order_windows"), "minute_v1.order_windows") if window}
    require(
        superseded <= v1_windows,
        "daytime_inclusion.supersedes.order_windows: v1에 없는 order window를 대체할 수 없습니다",
    )
    for window, mode in modes.items():
        if mode["daytime_included"] and window in v1_windows:
            require(
                window in superseded,
                f"order_window {window}: v1은 주간 제외, 형제 계약은 주간 포함인데 supersedes가 없습니다",
            )
        if not mode["daytime_included"]:
            require(
                window not in superseded,
                f"order_window {window}: 주간 제외 창을 supersedes로 대체할 수 없습니다",
            )
    seen: set[str] = set()
    for case in require_list(sibling.get("cases"), "daytime_inclusion.cases"):
        case = require_object(case, "daytime_inclusion.cases[]")
        case_id = case.get("id")
        require_string(case_id, "daytime_inclusion.cases[].id")
        require(case_id not in seen, f"daytime_inclusion.cases: 중복 id {case_id}")
        seen.add(case_id)
        require_boolean(case.get("include_when_daytime"), f"daytime_inclusion.cases.{case_id}.include_when_daytime")
        require_boolean(case.get("include_when_non_daytime"), f"daytime_inclusion.cases.{case_id}.include_when_non_daytime")
        code = case.get("expected_session_code")
        require(
            not case["include_when_non_daytime"] or case["include_when_daytime"],
            f"daytime_inclusion.cases.{case_id}: 비주간 포함 봉은 주간 모드에도 포함되어야 합니다",
        )
        require(
            code != "closed" or not (case["include_when_daytime"] or case["include_when_non_daytime"]),
            f"daytime_inclusion.cases.{case_id}: closed 봉은 어느 모드에도 포함될 수 없습니다",
        )
        require(
            code != "daytime" or not case["include_when_non_daytime"],
            f"daytime_inclusion.cases.{case_id}: 주간 세션 봉은 비주간 모드에 포함될 수 없습니다",
        )
    parity = require_object(sibling.get("daytime_midnight_wrap_parity"), "daytime_inclusion.daytime_midnight_wrap_parity")
    for key in ("expected_sha256_daytime", "expected_sha256_non_daytime"):
        require_string(parity.get(key), f"daytime_inclusion.daytime_midnight_wrap_parity.{key}")
    print("Validated US minute daytime-inclusion sibling contract")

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

def snapshot_worktree(
    paths: tuple[str, ...] | list[str], root: Path = REPO_ROOT
) -> dict[str, bytes | None]:
    """Capture generated paths before regeneration overwrites the worktree."""
    return {
        relative: (root / relative).read_bytes() if (root / relative).is_file() else None
        for relative in paths
    }

def restore_worktree(
    snapshot: dict[str, bytes | None], root: Path = REPO_ROOT
) -> None:
    """Restore the snapshot; delete files that did not exist before regeneration."""
    for relative, content in snapshot.items():
        target = root / relative
        if content is None:
            if target.exists():
                target.unlink()
        elif not target.is_file() or target.read_bytes() != content:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)

def regeneration_drift(
    snapshot: dict[str, bytes | None], root: Path = REPO_ROOT
) -> list[str]:
    """Report paths whose worktree bytes regeneration changed."""
    drift = []
    for relative, content in snapshot.items():
        target = root / relative
        after = target.read_bytes() if target.is_file() else None
        if after != content:
            drift.append(relative)
    return drift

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
