#!/usr/bin/env python3
"""F4 NXT 1분봉 수집 공백 203 code-day를 재도출·복구한다.

NXT 거래소 일별 원천 ``accTdQty``와 현 1분봉을 대조해 2026-08-17 감사의
전체결손 115·5% 초과 부분결손 39·v=0 스텁 49건을 다시 찾는다. dry-run은
복구 plan만 ``repair-ledger/f4-plan.json``에 원자 기록하고 네트워크·원본 쓰기는
하지 않는다. 실행은 plan이 정확히 203건일 때만, 04:00~09:00 KST와 provider-wide
coordinator 아래 t8452(N)를 사용한다. 생략된 호출 상한을 plan 크기에서 만들지 않고 유한
대상 목록을 끝까지 처리하며, operator가 ``--max-calls``를 명시한 실행만 취소 guard를 쓴다.
새 일자의 합계가 거래소 원천과 정확히
같을 때만 원본을 교체하고 기존 일자 행은 복원용 sidecar에 먼저 fsync한다.
원천 불일치는 ``examined`` 커서에 남겨 다음 야간에는 미시도 건부터 이어 가되,
네트워크·파싱 오류는 판별로 승격하지 않고 다음 밤 다시 시도한다. 역사 응답을 다시
재검증할 이유가 생겼을 때만 ``--retry-rejected``로 원천 불일치 건을 다시 연다.
원천과 어긋난 fresh 행은 정본 스토어에 쓰지 않되 ``repair-ledger/rejected/f4``에 원자
보존해, 재호출 없이 원인 분석·복구 판단을 다시 할 수 있게 한다.
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import importlib.util
import json
import os
import sys
from datetime import datetime, timedelta, timezone
from decimal import Decimal, InvalidOperation
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent
if str(SCRIPT_DIRECTORY) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIRECTORY))
from candle_csv_validation import (
    LocalStoreDataError,
    ProviderPayloadError,
    validate_candle_lines,
)

REPOSITORY_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DATA_ROOT = REPOSITORY_ROOT / "data"
DEFAULT_ENV = REPOSITORY_ROOT / ".env"
UTC = timezone.utc
KST = timezone(timedelta(hours=9))
SAFE_HOURS = range(4, 9)
CLUSTER = {
    "2026-07-13",
    "2026-07-27",
    "2026-07-28",
    "2026-07-29",
    "2026-07-30",
    "2026-07-31",
}
SINGLES = {("004700", "2026-04-21")}
RETRYABLE_FETCH_ERRORS = (
    OSError,
    ValueError,
    RuntimeError,
    KeyError,
    TypeError,
    IndexError,
    AttributeError,
)
PROVIDER_PAYLOAD_RETRY_LIMIT = 2


class NonStandardJSONNumber:
    """A parse_constant sentinel that is always rejected by the archive contract."""

    def __init__(self, token: str) -> None:
        self.token = token


class ArchiveDataInvalid(ValueError):
    """Persistent NXT archive corruption; broker retries cannot repair it."""

    def __init__(self, errors: list[dict[str, object]]) -> None:
        self.errors = tuple(errors)
        super().__init__(f"NXT archive data_invalid: {len(errors)} row(s)")


def parse_archive_volume(value: object) -> int:
    if isinstance(value, NonStandardJSONNumber):
        raise TypeError("nonstandard_json_constant")
    if isinstance(value, bool):
        raise TypeError("boolean_volume")
    if value is None:
        raise ValueError("missing_volume")
    try:
        numeric = value if isinstance(value, Decimal) else Decimal(str(value).strip())
    except (InvalidOperation, ValueError):
        raise ValueError("unparseable_volume") from None
    if not numeric.is_finite():
        raise ValueError("nonfinite_volume")
    if numeric < 0:
        raise ValueError("negative_volume")
    if numeric != numeric.to_integral_value():
        raise ValueError("fractional_volume")
    return int(numeric)


def archive_error(
    *, path: Path, day: str, row_number: int | None, code: str | None,
    reason: str, value: object = None,
) -> dict[str, object]:
    raw_value = value.token if isinstance(value, NonStandardJSONNumber) else repr(value)
    return {
        "status": "data_invalid",
        "origin": str(path),
        "day": day,
        "row_number": row_number,
        "code": code,
        "field": "accTdQty",
        "reason": reason,
        "raw_type": type(value).__name__,
        "raw_value": raw_value[:256],
    }


def common_module():
    path = Path(__file__).with_name("repair-w2-minute-gaps.py")
    spec = importlib.util.spec_from_file_location("mtd_w2_repair", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"공용 복구 모듈을 읽지 못함: {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def load_archive_volumes(archive_dir: Path) -> dict[tuple[str, str], int]:
    volumes: dict[tuple[str, str], int] = {}
    errors: list[dict[str, object]] = []
    for path in sorted(archive_dir.glob("bt_*.json")):
        token = path.stem[3:11]
        if len(token) != 8:
            continue
        day = f"{token[:4]}-{token[4:6]}-{token[6:8]}"
        try:
            payload = json.loads(
                path.read_text(encoding="utf-8"),
                parse_float=Decimal,
                parse_int=Decimal,
                parse_constant=NonStandardJSONNumber,
            )
        except json.JSONDecodeError as exc:
            errors.append(
                archive_error(
                    path=path,
                    day=day,
                    row_number=exc.lineno,
                    code=None,
                    reason="invalid_json",
                    value=exc.msg,
                )
            )
            continue
        if not isinstance(payload, dict) or not isinstance(
            payload.get("brdinfoTimeList"), list
        ):
            errors.append(
                archive_error(
                    path=path,
                    day=day,
                    row_number=None,
                    code=None,
                    reason="invalid_archive_shape",
                    value=payload,
                )
            )
            continue
        for row_number, row in enumerate(payload["brdinfoTimeList"], start=1):
            if not isinstance(row, dict):
                errors.append(
                    archive_error(
                        path=path,
                        day=day,
                        row_number=row_number,
                        code=None,
                        reason="invalid_row_shape",
                        value=row,
                    )
                )
                continue
            raw = str(row.get("isuSrdCd") or "").strip()
            code = raw.removeprefix("A")
            if len(code) == 6:
                value = row.get("accTdQty") if "accTdQty" in row else None
                try:
                    volumes[(code, day)] = parse_archive_volume(value)
                except (TypeError, ValueError) as exc:
                    errors.append(
                        archive_error(
                            path=path,
                            day=day,
                            row_number=row_number,
                            code=code,
                            reason=str(exc),
                            value=value,
                        )
                    )
    if errors:
        raise ArchiveDataInvalid(errors)
    return volumes


def derive_targets(data_root: Path) -> list[dict[str, object]]:
    store = data_root / "candle-store" / "equity"
    volumes = load_archive_volumes(data_root / "nxt-archiver" / "archive" / "raw")
    targets = []
    for path in sorted((store / "nxt" / "1m").glob("*.csv")):
        if path.stat().st_size == 0:
            continue
        parsed_rows = validate_candle_lines(
            path.read_text(encoding="utf-8").splitlines(),
            origin=str(path),
            error_type=LocalStoreDataError,
        )
        aggregate: dict[str, list[int]] = {}
        for row in parsed_rows:
            day = datetime.fromtimestamp(row.timestamp, KST).date().isoformat()
            values = aggregate.setdefault(day, [0, 0])
            values[0] += 1
            values[1] += row.volume
        if not aggregate:
            continue
        first_day, last_day = min(aggregate), max(aggregate)
        daily_days = set()
        daily_path = store / "nxt" / "D" / path.name
        if daily_path.exists():
            daily_rows = validate_candle_lines(
                daily_path.read_text(encoding="utf-8").splitlines(),
                origin=str(daily_path),
                error_type=LocalStoreDataError,
                daily_utc_midnight=True,
            )
            daily_days.update(
                datetime.fromtimestamp(row.timestamp, UTC).date().isoformat()
                for row in daily_rows
            )
        for day in sorted(daily_days):
            if first_day <= day <= last_day and day not in aggregate:
                targets.append(
                    {
                        "code": path.stem,
                        "day": day,
                        "reason": "whole_day_missing",
                        "cur_bars": 0,
                        "cur_vol": 0,
                        "archive_vol": volumes.get((path.stem, day)),
                    }
                )
        for day, (bars, volume) in aggregate.items():
            archive_volume = volumes.get((path.stem, day))
            if archive_volume is None or archive_volume <= 0:
                continue
            if day not in CLUSTER and (path.stem, day) not in SINGLES:
                continue
            reason = None
            if volume == 0:
                reason = "stub_zero_volume"
            elif (archive_volume - volume) / archive_volume > 0.05:
                reason = "partial_gt5pct"
            if reason:
                targets.append(
                    {
                        "code": path.stem,
                        "day": day,
                        "reason": reason,
                        "cur_bars": bars,
                        "cur_vol": volume,
                        "archive_vol": archive_volume,
                    }
                )
    return sorted(targets, key=lambda row: (row["code"], row["day"]))


def build_plan(data_root: Path) -> dict[str, object]:
    targets = derive_targets(data_root)
    by_reason = collections.Counter(row["reason"] for row in targets)
    by_day = collections.Counter(row["day"] for row in targets)
    return {
        "schema_version": 1,
        "generated_at": datetime.now(UTC).isoformat(),
        "n_targets": len(targets),
        "by_reason": dict(by_reason),
        "by_day": by_day.most_common(),
        "estimated_ls_calls": f"{len(targets)}~{2 * len(targets)}",
        "targets": targets,
    }


def examined_keys(state: dict[str, object]) -> set[str]:
    """현행 커서 또는 구 상태의 결과 키에서 판별 완료 집합을 복원한다."""
    results = state.get("results") or {}
    error_keys = {
        str(key)
        for key, value in results.items()
        if isinstance(value, dict) and value.get("status") == "error"
    }
    if "examined" in state:
        return {str(key) for key in state.get("examined") or []} - error_keys
    return {
        str(key)
        for key, value in results.items()
        if isinstance(value, dict) and value.get("status") in {"fixed", "skipped"}
    }


def daily_volume(data_root: Path, code: str, day: str) -> int | None:
    """UTC 자정 날짜형인 NXT 일봉에서 해당 거래일 거래량을 읽는다."""
    path = data_root / "candle-store" / "equity" / "nxt" / "D" / f"{code}.csv"
    if not path.exists():
        return None
    target_ts = int(datetime.strptime(day, "%Y-%m-%d").replace(tzinfo=UTC).timestamp())
    rows = validate_candle_lines(
        path.read_text(encoding="utf-8").splitlines(),
        origin=str(path),
        error_type=LocalStoreDataError,
        work_key=f"{code}:{day}",
        daily_utc_midnight=True,
    )
    for row in rows:
        if row.timestamp == target_ts:
            return row.volume
    return None


def annotate_mismatch(
    data_root: Path, code: str, day: str, result: dict[str, object]
) -> None:
    """공식 archive와 독립적인 로컬 LS 일봉 대조를 상태 증거에 더한다."""
    value = daily_volume(data_root, code, day)
    archive = result.get("archive_volume")
    result["daily_volume"] = value
    if value is None or not isinstance(archive, int):
        result["daily_vs_archive"] = "absent"
    elif value == archive:
        result["daily_vs_archive"] = "match"
    elif value > archive:
        result["daily_vs_archive"] = "higher"
    else:
        result["daily_vs_archive"] = "lower"


def enrich_existing_mismatches(
    data_root: Path, state: dict[str, object]
) -> dict[str, int]:
    """v1의 aggregate-only 거부 결과를 로컬 일봉 근거로 무네트워크 보강한다."""
    counts: collections.Counter[str] = collections.Counter()
    results = state.get("results") or {}
    if not isinstance(results, dict):
        return {}
    store_data_invalid = {str(key) for key in state.get("store_data_invalid") or []}
    for key, raw_result in results.items():
        if str(key) in store_data_invalid:
            continue
        if not isinstance(raw_result, dict) or raw_result.get("status") != "skipped":
            continue
        code, separator, day = str(key).partition(":")
        if not separator:
            continue
        annotate_mismatch(data_root, code, day, raw_result)
        counts[str(raw_result["daily_vs_archive"])] += 1
    return dict(counts)


def rejected_response_path(data_root: Path, code: str, day: str) -> Path:
    return data_root / "operations" / "repair-ledger" / "rejected" / "f4" / code / f"{day}.csv"


def preserve_rejected_response(
    common: object, data_root: Path, code: str, day: str, fresh: list[str]
) -> tuple[Path, str]:
    path = rejected_response_path(data_root, code, day)
    common.atomic_lines(path, fresh, preserve_mode=False)
    payload = "".join(f"{line.rstrip()}\n" for line in fresh).encode()
    return path, hashlib.sha256(payload).hexdigest()


def fetch_target(client: object, target: dict[str, object]) -> tuple[list[str], int]:
    """NXT 대상 한 건을 읽고 비교 가능한 거래량까지 같은 오류 경계에서 파싱한다."""
    fresh = client.minute_day(target["code"], target["day"], exchange="N")
    start = int(
        datetime.strptime(str(target["day"]), "%Y-%m-%d")
        .replace(tzinfo=KST)
        .timestamp()
    )
    rows = validate_candle_lines(
        fresh,
        origin="LS t8452 OutBlock1",
        error_type=ProviderPayloadError,
        work_key=f"{target['code']}:{target['day']}",
        expected_start=start,
        expected_end=start + 86400,
    )
    fresh_volume = sum(row.volume for row in rows)
    return fresh, fresh_volume


def execute(
    data_root: Path,
    env_path: Path,
    plan: dict[str, object],
    state_path: Path,
    max_calls: int | None,
    retry_rejected: bool = False,
) -> int:
    common = common_module()
    now = datetime.now(KST)
    if now.hour not in SAFE_HOURS:
        print(f"실행 차단: 현재 {now:%H:%M} KST, 허용 창은 04:00~09:00")
        return 2
    if plan.get("n_targets") != 203:
        print(f"실행 차단: F4 dry-run 지문이 203이 아님({plan.get('n_targets')})")
        return 2
    store = data_root / "candle-store" / "equity" / "nxt" / "1m"
    if not os.access(store, os.W_OK):
        print(
            f"실행 차단: {store}에 원자 파일을 만들 권한이 없음 — 데이터 소유 권한으로 재실행"
        )
        return 2
    state = (
        json.loads(state_path.read_text(encoding="utf-8"))
        if state_path.exists()
        else {
            "schema_version": 1,
            "created_at": datetime.now(UTC).isoformat(),
            "targets": plan["targets"],
            "completed": [],
            "examined": [],
            "results": {},
            "calls_total": 0,
        }
    )
    try:
        enrich_existing_mismatches(data_root, state)
    except LocalStoreDataError as exc:
        key = exc.work_key or "local-store"
        store_data_invalid = set(state.get("store_data_invalid") or [])
        store_data_invalid.add(key)
        state["store_data_invalid"] = sorted(store_data_invalid)
        state["results"][key] = {"status": "store_data_invalid", **exc.as_dict()}
        state["updated_at"] = datetime.now(UTC).isoformat()
        common.atomic_json(state_path, state)
        print(f"실행 차단: {exc} — LS 호출 0건")
        return 3
    common.atomic_json(state_path, state)
    completed = set(state.get("completed", []))
    examined = examined_keys(state)
    if retry_rejected:
        examined = set(completed)
        state["examined"] = sorted(examined)
        state["updated_at"] = datetime.now(UTC).isoformat()
        common.atomic_json(state_path, state)
    client = common.LSClient(env_path, max_calls, caller="repair-f4")
    accounted = fixed = skipped = errors = 0
    for target in state["targets"]:
        key = f"{target['code']}:{target['day']}"
        if key in examined:
            continue
        try:
            fresh, fresh_volume = fetch_target(client, target)
        except common.BudgetExhausted:
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted
            )
            state["updated_at"] = datetime.now(UTC).isoformat()
            common.atomic_json(state_path, state)
            break
        except ProviderPayloadError as exc:
            errors += 1
            prior = state["results"].get(key, {})
            attempts = (
                int(prior.get("provider_payload_attempts", 0)) + 1
                if isinstance(prior, dict)
                else 1
            )
            rejected_path, rejected_sha256 = preserve_rejected_response(
                common,
                data_root,
                target["code"],
                target["day"],
                list(exc.payload_lines),
            )
            terminal = attempts >= PROVIDER_PAYLOAD_RETRY_LIMIT
            state["results"][key] = {
                "status": (
                    "provider_payload_invalid"
                    if terminal
                    else "provider_payload_invalid_retryable"
                ),
                "provider_payload_attempts": attempts,
                "provider_payload_retry_limit": PROVIDER_PAYLOAD_RETRY_LIMIT,
                "rejected_path": str(rejected_path.relative_to(data_root)),
                "rejected_sha256": rejected_sha256,
                **exc.as_dict(),
            }
            if terminal:
                examined.add(key)
            state["examined"] = sorted(examined)
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted
            )
            accounted = client.calls
            state["updated_at"] = datetime.now(UTC).isoformat()
            common.atomic_json(state_path, state)
            continue
        except RETRYABLE_FETCH_ERRORS as exc:
            errors += 1
            state["results"][key] = {"status": "error", "reason": str(exc)}
            # 오류는 원천 불일치 판정이 아니다. calls_total은 즉시 보존하되 examined에
            # 넣지 않아 다음 야간 실행이 같은 대상을 다시 시도하게 한다.
            state["examined"] = sorted(examined)
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted
            )
            accounted = client.calls
            state["updated_at"] = datetime.now(UTC).isoformat()
            common.atomic_json(state_path, state)
            continue
        else:
            archive_volume = target.get("archive_vol")
            if not fresh or archive_volume is None or fresh_volume != archive_volume:
                skipped += 1
                rejected_path, rejected_sha256 = preserve_rejected_response(
                    common, data_root, target["code"], target["day"], fresh
                )
                result = {
                    "status": "skipped",
                    "fresh_rows": len(fresh),
                    "fresh_volume": fresh_volume,
                    "archive_volume": archive_volume,
                    "reason": "거래소 원천 거래량과 불일치",
                    "rejected_path": str(rejected_path.relative_to(data_root)),
                    "rejected_sha256": rejected_sha256,
                }
                annotate_mismatch(data_root, target["code"], target["day"], result)
                state["results"][key] = result
            else:
                source = (
                    data_root / "candle-store" / "equity" / "nxt" / "1m" / f"{target['code']}.csv"
                )
                backup = (
                    data_root
                    / "operations"
                    / "repair-ledger"
                    / "backups"
                    / "f4"
                    / target["code"]
                    / f"{target['day']}.csv"
                )
                before, after = common.replace_day(source, backup, target["day"], fresh)
                fixed += 1
                completed.add(key)
                state["completed"] = sorted(completed)
                state["results"][key] = {
                    "status": "fixed",
                    "before": before,
                    "after": after,
                    "volume": fresh_volume,
                }
        examined.add(key)
        state["examined"] = sorted(examined)
        state["calls_total"] = int(state.get("calls_total", 0)) + (
            client.calls - accounted
        )
        accounted = client.calls
        state["updated_at"] = datetime.now(UTC).isoformat()
        common.atomic_json(state_path, state)
    remaining = len(state["targets"]) - len(examined)
    rejected = len(examined) - len(completed)
    print(
        f"F4 run: fixed_now={fixed} skipped_now={skipped} errors_now={errors} "
        f"examined={len(examined)}/{len(state['targets'])} fixed_total={len(completed)} "
        f"rejected={rejected} unexamined={remaining}"
    )
    if remaining:
        return 3
    return 0 if rejected == 0 else 4


def restore(data_root: Path, state_path: Path) -> int:
    common = common_module()
    state = json.loads(state_path.read_text(encoding="utf-8"))
    targets = {f"{row['code']}:{row['day']}": row for row in state["targets"]}
    for key in reversed(state.get("completed", [])):
        target = targets[key]
        source = data_root / "candle-store" / "equity" / "nxt" / "1m" / f"{target['code']}.csv"
        backup = (
            data_root
            / "operations"
            / "repair-ledger"
            / "backups"
            / "f4"
            / target["code"]
            / f"{target['day']}.csv"
        )
        common.restore_day(source, backup, target["day"])
    state["restored_at"] = datetime.now(UTC).isoformat()
    common.atomic_json(state_path, state)
    print(f"F4 restore: {len(state.get('completed', []))} code-day")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="F4 NXT 분봉 공백 수리")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--execute", action="store_true")
    mode.add_argument("--restore", action="store_true")
    mode.add_argument(
        "--audit-state",
        action="store_true",
        help="기존 원천 불일치 결과를 로컬 NXT 일봉으로 보강(네트워크 0건)",
    )
    parser.add_argument("--data-root", type=Path, default=DEFAULT_DATA_ROOT)
    parser.add_argument("--env-file", type=Path, default=DEFAULT_ENV)
    parser.add_argument("--plan", type=Path)
    parser.add_argument("--state", type=Path)
    parser.add_argument(
        "--max-calls",
        type=int,
        help="operator가 명시한 실행에만 적용하는 취소 guard; 생략 시 call-count 제한 없음",
    )
    parser.add_argument(
        "--retry-rejected",
        action="store_true",
        help="이미 판별한 원천 불일치 건을 새 근거에 따라 명시적으로 다시 조회",
    )
    args = parser.parse_args()
    data_root = args.data_root.resolve()
    plan_path = args.plan or data_root / "operations" / "repair-ledger" / "f4-plan.json"
    state_path = args.state or data_root / "operations" / "repair-ledger" / "f4-repair-state.json"
    if args.audit_state:
        if not state_path.exists():
            print(f"상태 원장이 없음: {state_path}")
            return 2
        state = json.loads(state_path.read_text(encoding="utf-8"))
        counts = enrich_existing_mismatches(data_root, state)
        common_module().atomic_json(state_path, state)
        print(f"F4 state audit: {counts} (네트워크 0건 · 캔들 스토어 쓰기 0건)")
        return 0
    if args.restore:
        return restore(data_root, state_path)
    if args.execute:
        if not plan_path.exists():
            print("실행 차단: 먼저 dry-run plan을 생성해야 함")
            return 2
        plan = json.loads(plan_path.read_text(encoding="utf-8"))
        max_calls = args.max_calls
        if max_calls is not None and max_calls < 1:
            print("--max-calls는 양의 정수여야 함")
            return 2
        return execute(
            data_root,
            args.env_file,
            plan,
            state_path,
            max_calls,
            retry_rejected=args.retry_rejected,
        )
    try:
        plan = build_plan(data_root)
    except ArchiveDataInvalid as exc:
        diagnostic_path = data_root / "operations" / "repair-ledger" / "f4-archive-data-invalid.json"
        diagnostic = {
            "schema_version": 1,
            "status": "data_invalid",
            "generated_at": datetime.now(UTC).isoformat(),
            "errors": list(exc.errors),
        }
        common_module().atomic_json(diagnostic_path, diagnostic)
        print(
            f"실행 차단: NXT archive data_invalid {len(exc.errors)}건 — "
            f"LS/KIS 호출 0건, 진단={diagnostic_path}"
        )
        return 3
    common_module().atomic_json(plan_path, plan)
    print(f"대상 {plan['n_targets']}건  사유별 {plan['by_reason']}")
    print(f"날짜별: {plan['by_day']}")
    print(f"plan: {plan_path}")
    print("DRY-RUN: 네트워크 0건 · 원본 쓰기 0건")
    return 0 if plan["n_targets"] == 203 else 2


if __name__ == "__main__":
    raise SystemExit(main())
