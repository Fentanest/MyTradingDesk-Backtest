"""Shared generated-artifact drift verification engine (WTS/BT byte 0-diff).

Repository scripts retain only their expected path manifests, contract-specific
validation declarations and regeneration commands.
"""

from __future__ import annotations

from datetime import datetime
import json
from pathlib import Path
import re
import shutil
import subprocess
from typing import Any, Iterable

from .utils import ContractError, require


def require_object(value: Any, where: str) -> dict[str, Any]:
    require(isinstance(value, dict), f"{where}: object여야 합니다")
    return value


def require_list(value: Any, where: str) -> list[Any]:
    require(isinstance(value, list) and value, f"{where}: 비어 있지 않은 array여야 합니다")
    return value


def require_string(value: Any, where: str) -> None:
    require(
        isinstance(value, str) and bool(value.strip()),
        f"{where}: 비어 있지 않은 string이어야 합니다",
    )


def require_integer(value: Any, where: str) -> None:
    require(isinstance(value, int) and not isinstance(value, bool), f"{where}: integer여야 합니다")


def require_boolean(value: Any, where: str) -> None:
    require(isinstance(value, bool), f"{where}: boolean이어야 합니다")


def load_contract(
    name: str, open_api_root: Path, repo_root: Path
) -> dict[str, Any]:
    path = open_api_root / "contracts" / name
    try:
        relative = path.relative_to(repo_root)
    except ValueError:
        relative = path
    require(path.is_file(), f"필수 계약 파일이 없습니다: {relative}")
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ContractError(f"{relative}: 유효한 JSON이 아닙니다: {exc}") from exc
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


def validate_boundary_window(
    value: Any,
    where: str,
    label_keys: tuple[str, ...],
    boundaries: dict[str, int],
) -> None:
    window = require_object(value, where)
    for key in label_keys:
        require_string(window.get(key), f"{where}.{key}")
    require_string(window.get("start_boundary"), f"{where}.start_boundary")
    require_string(window.get("end_boundary"), f"{where}.end_boundary")
    start_name = window["start_boundary"]
    end_name = window["end_boundary"]
    require(start_name in boundaries, f"{where}: 없는 시작 경계 {start_name!r}")
    require(end_name in boundaries, f"{where}: 없는 종료 경계 {end_name!r}")
    require(
        boundaries[start_name] < boundaries[end_name],
        f"{where}: 시간 범위가 유효하지 않습니다",
    )
    require(
        "start_second" not in window and "end_second" not in window,
        f"{where}: 숫자 시간 복제를 금지합니다",
    )


def validate_us_minute_parity_contract(
    open_api_root: Path, repo_root: Path
) -> None:
    """Shape-only check of the shared US minute chronological parity contract."""
    name = "us-minute-chronological-parity-v1.json"
    contract = load_contract(name, open_api_root, repo_root)
    require(contract.get("schema_version") == 1, f"{name}.schema_version: 1이어야 합니다")
    require_string(contract.get("byte_encoding"), f"{name}.byte_encoding")
    windows = require_list(contract.get("order_windows"), f"{name}.order_windows")
    for index, value in enumerate(windows):
        require(
            value is None or isinstance(value, str),
            f"{name}.order_windows[{index}]: string 또는 null이어야 합니다",
        )

    def validate_rows(rows: Any, where: str, *, case_fields: bool) -> None:
        for index, value in enumerate(require_list(rows, where)):
            row = require_object(value, f"{where}[{index}]")
            for key in ("start_et", "visible_et"):
                require_string(row.get(key), f"{where}[{index}].{key}")
                try:
                    datetime.fromisoformat(row[key])
                except ValueError as exc:
                    raise ContractError(
                        f"{where}[{index}].{key}: ISO-8601이어야 합니다: {exc}"
                    ) from exc
            ohlcv = row.get("ohlcv")
            require(
                isinstance(ohlcv, list)
                and len(ohlcv) == 5
                and all(
                    isinstance(v, (int, float)) and not isinstance(v, bool)
                    for v in ohlcv
                ),
                f"{where}[{index}].ohlcv: 숫자 5개여야 합니다",
            )
            if case_fields:
                require_boolean(row.get("include"), f"{where}[{index}].include")
                volume = row.get("regular_session_volume", 0)
                require(
                    volume is None
                    or (isinstance(volume, (int, float)) and not isinstance(volume, bool)),
                    f"{where}[{index}].regular_session_volume: 숫자 또는 null이어야 합니다",
                )

    cases = require_list(contract.get("equity_cases"), f"{name}.equity_cases")
    require(len(cases) >= 3, f"{name}.equity_cases: 3건 이상이어야 합니다")
    seen_ids: set[str] = set()
    for index, value in enumerate(cases):
        where = f"{name}.equity_cases[{index}]"
        case = require_object(value, where)
        require_string(case.get("id"), f"{where}.id")
        require(case["id"] not in seen_ids, f"{where}.id: 중복 {case['id']!r}")
        seen_ids.add(case["id"])
        require_integer(case.get("minutes"), f"{where}.minutes")
        require(case["minutes"] > 0, f"{where}.minutes: 양수여야 합니다")
        require_string(case.get("as_of_et"), f"{where}.as_of_et")
        try:
            datetime.fromisoformat(case["as_of_et"])
        except ValueError as exc:
            raise ContractError(f"{where}.as_of_et: ISO-8601이어야 합니다: {exc}") from exc
        require(
            isinstance(case.get("expected_sha256"), str)
            and re.fullmatch(r"[0-9a-f]{64}", case["expected_sha256"]) is not None,
            f"{where}.expected_sha256: 소문자 hex 64자여야 합니다",
        )
        validate_rows(case.get("rows"), f"{where}.rows", case_fields=True)

    index_fixture = require_object(contract.get("stage_c_index"), f"{name}.stage_c_index")
    for key in ("symbol", "provider", "early_close_et"):
        require_string(index_fixture.get(key), f"{name}.stage_c_index.{key}")
    require_integer(index_fixture.get("minutes"), f"{name}.stage_c_index.minutes")
    holidays = require_list(
        index_fixture.get("holidays_et"), f"{name}.stage_c_index.holidays_et"
    )
    for index, value in enumerate(holidays):
        require_string(value, f"{name}.stage_c_index.holidays_et[{index}]")
    validate_rows(index_fixture.get("rows"), f"{name}.stage_c_index.rows", case_fields=False)
    for index, value in enumerate(
        require_list(index_fixture.get("cases"), f"{name}.stage_c_index.cases")
    ):
        where = f"{name}.stage_c_index.cases[{index}]"
        case = require_object(value, where)
        require_string(case.get("id"), f"{where}.id")
        require_string(case.get("at_et"), f"{where}.at_et")
        require("expected_visible_et" in case, f"{where}.expected_visible_et: 키가 있어야 합니다")
        visible = case["expected_visible_et"]
        require(
            visible is None or isinstance(visible, str),
            f"{where}.expected_visible_et: string 또는 null이어야 합니다",
        )
    print(f"Validated contract schema: {name}")


def validate_us_minute_daytime_inclusion_contract(
    open_api_root: Path,
    repo_root: Path,
    v1: dict[str, Any] | None = None,
    sibling: dict[str, Any] | None = None,
) -> None:
    """The daytime-inclusion contract may supersede v1 only for declared order windows."""
    v1 = (
        load_contract("us-minute-chronological-parity-v1.json", open_api_root, repo_root)
        if v1 is None
        else v1
    )
    sibling = (
        load_contract(
            "us-minute-daytime-inclusion-contract.json", open_api_root, repo_root
        )
        if sibling is None
        else sibling
    )
    require(sibling.get("version") == 1, "daytime_inclusion.version: 1이어야 합니다")
    require(
        sibling.get("extends") == "us-session-contract.json",
        "daytime_inclusion.extends: us-session-contract.json",
    )
    modes = require_object(
        sibling.get("strategy_input_modes"), "daytime_inclusion.strategy_input_modes"
    )
    for window, mode in modes.items():
        mode = require_object(mode, f"daytime_inclusion.strategy_input_modes.{window}")
        require_string(
            mode.get("input_mode"),
            f"daytime_inclusion.strategy_input_modes.{window}.input_mode",
        )
        require_boolean(
            mode.get("daytime_included"),
            f"daytime_inclusion.strategy_input_modes.{window}.daytime_included",
        )
        require_integer(
            mode.get("minutes_per_day"),
            f"daytime_inclusion.strategy_input_modes.{window}.minutes_per_day",
        )
    supersedes = require_object(
        sibling.get("supersedes"), "daytime_inclusion.supersedes"
    )
    require(
        supersedes.get("file") == "us-minute-chronological-parity-v1.json",
        "daytime_inclusion.supersedes.file: us-minute-chronological-parity-v1.json이어야 합니다",
    )
    superseded = set(
        require_list(
            supersedes.get("order_windows"),
            "daytime_inclusion.supersedes.order_windows",
        )
    )
    require_string(
        supersedes.get("decision"), "daytime_inclusion.supersedes.decision"
    )
    v1_windows = {
        window
        for window in require_list(v1.get("order_windows"), "minute_v1.order_windows")
        if window
    }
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
        require_boolean(
            case.get("include_when_daytime"),
            f"daytime_inclusion.cases.{case_id}.include_when_daytime",
        )
        require_boolean(
            case.get("include_when_non_daytime"),
            f"daytime_inclusion.cases.{case_id}.include_when_non_daytime",
        )
        code = case.get("expected_session_code")
        require(
            not case["include_when_non_daytime"] or case["include_when_daytime"],
            f"daytime_inclusion.cases.{case_id}: 비주간 포함 봉은 주간 모드에도 포함되어야 합니다",
        )
        require(
            code != "closed"
            or not (case["include_when_daytime"] or case["include_when_non_daytime"]),
            f"daytime_inclusion.cases.{case_id}: closed 봉은 어느 모드에도 포함될 수 없습니다",
        )
        require(
            code != "daytime" or not case["include_when_non_daytime"],
            f"daytime_inclusion.cases.{case_id}: 주간 세션 봉은 비주간 모드에 포함될 수 없습니다",
        )
    parity = require_object(
        sibling.get("daytime_midnight_wrap_parity"),
        "daytime_inclusion.daytime_midnight_wrap_parity",
    )
    for key in ("expected_sha256_daytime", "expected_sha256_non_daytime"):
        require_string(
            parity.get(key), f"daytime_inclusion.daytime_midnight_wrap_parity.{key}"
        )
        require(
            re.fullmatch(r"[0-9a-f]{64}", parity[key]) is not None,
            f"daytime_inclusion.daytime_midnight_wrap_parity.{key}: 소문자 hex 64자여야 합니다",
        )
    print("Validated US minute daytime-inclusion sibling contract")


# Backward-compatible alias used by the BT script.
validate_us_minute_sibling_contracts = validate_us_minute_daytime_inclusion_contract


def run(label: str, *command: str, cwd: Path, quiet: bool = False) -> None:
    print(f"\n════ {label}", flush=True)
    subprocess.run(
        command,
        cwd=cwd,
        check=True,
        stdout=subprocess.DEVNULL if quiet else None,
    )


def collect_actual_outputs(
    repo_root: Path,
    open_api_root: Path,
    single_outputs: Iterable[Path],
    directory_patterns: Iterable[tuple[str, str]],
    trees: Iterable[Path],
) -> set[str]:
    actual: set[str] = set()
    for path in single_outputs:
        if path.is_file():
            actual.add(path.relative_to(repo_root).as_posix())
    for directory, pattern in directory_patterns:
        for path in (open_api_root / directory).glob(pattern):
            if path.is_file():
                actual.add(path.relative_to(repo_root).as_posix())
    for tree in trees:
        for path in tree.rglob("*"):
            if path.is_file():
                actual.add(path.relative_to(repo_root).as_posix())
    return actual


def validate_output_manifest(
    expected_generated_paths: Iterable[str], actual: set[str]
) -> None:
    paths = tuple(expected_generated_paths)
    expected = set(paths)
    require(
        len(expected) == len(paths),
        "생성물 허용목록에 중복 경로가 있습니다",
    )
    missing = sorted(expected - actual)
    unexpected = sorted(actual - expected)
    if missing or unexpected:
        lines = ["생성물 명시 허용목록과 실제 파일 집합이 다릅니다."]
        lines.extend(f"  missing: {path}" for path in missing)
        lines.extend(f"  unexpected: {path}" for path in unexpected)
        raise ContractError("\n".join(lines))
    print(f"Validated explicit generated output manifest: {len(expected)} files")


def require_tools(
    tools: tuple[str, ...] = ("git", "node", "gofmt", "rustfmt")
) -> None:
    for tool in tools:
        require(shutil.which(tool) is not None, f"필수 생성 도구를 찾을 수 없습니다: {tool}")


def snapshot_worktree(
    paths: tuple[str, ...] | list[str], root: Path = Path(".")
) -> dict[str, bytes | None]:
    """Capture generated paths before regeneration overwrites the worktree."""
    return {
        relative: (root / relative).read_bytes()
        if (root / relative).is_file()
        else None
        for relative in paths
    }


def restore_worktree(
    snapshot: dict[str, bytes | None], root: Path = Path(".")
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
    snapshot: dict[str, bytes | None], root: Path = Path(".")
) -> list[str]:
    """Report paths whose worktree bytes regeneration changed."""
    drift = []
    for relative, content in snapshot.items():
        target = root / relative
        after = target.read_bytes() if target.is_file() else None
        if after != content:
            drift.append(relative)
    return drift
