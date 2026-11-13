#!/usr/bin/env python3
"""W2 KRX 1분봉 결손을 provider-wide LS 흐름 제어 아래 복구하고 재개한다.

입력은 ``regenerate-w2-worklist.py``가 현 스토어에서 만든 520종목/1,612일
전일 결손과 2026-07-28 절단 659종목이다. 전종목 full-history backfill은 이미
완료 체크포인트로 잠긴 대상을 다시 여는 문제를 해결하지 못하므로, 확정된 code-day만
LS t8452(K)로 다시 받는다. 2026-08-28 종결 감사에서 t8452가 자료 없음으로 남긴 8건은
KRX 공식 일별 원천으로 먼저 재판정하고, 거래가 확인된 6건만 KRX 전용 t8412를 한 번
사용한다. 첫 실행이 2,271개 작업을 상태 파일에 동결하고 각 성공
직후 fsync한다. 생략된 호출 상한을 plan 크기에서 만들지 않고 유한 작업목록을 끝까지
처리하며, operator가 ``--max-calls``를 명시한 실행만 취소 guard를 쓴다.

기본은 네트워크·쓰기 없는 dry-run이다. 실제 실행은 04:00~09:00 KST에만 허용한다.
원본 일자 행은 먼저 ``repair-ledger/backups/w2/``에 원자 보존되며 ``--restore``로
완료 작업을 역순 복원할 수 있다.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import tempfile
from datetime import datetime, timedelta, timezone
from pathlib import Path

SCRIPT_DIRECTORY = Path(__file__).resolve().parent
if str(SCRIPT_DIRECTORY) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIRECTORY))
from candle_csv_validation import (
    LocalStoreDataError,
    ProviderPayloadError,
    timestamp_prefix,
    validate_candle_lines,
)
from ls_request_coordinator import Coordinator, LSCoordinatedHTTPError

REPOSITORY_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DATA_ROOT = REPOSITORY_ROOT / "data"
DEFAULT_ENV = REPOSITORY_ROOT / ".env"
DEFAULT_CLOSEOUT_EVIDENCE = (
    REPOSITORY_ROOT / "scripts" / "tests" / "fixtures" / "w2-closeout-krx-20260828.json"
)
UTC = timezone.utc
KST = timezone(timedelta(hours=9))
SAFE_HOURS = range(4, 9)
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


class BudgetExhausted(RuntimeError):
    pass


class LSNoData(RuntimeError):
    """승인된 보조 TR도 정확한 자료 없음 응답을 돌려준 종결 판정 입력."""


def sha256_bytes(payload: bytes) -> str:
    return hashlib.sha256(payload).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def load_env(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        values[key.strip()] = value.strip().strip('"').strip("'")
    return values


def task_key(code: str, day: str) -> str:
    return f"{code}:{day}"


def plan_tasks(plan: dict[str, object]) -> list[dict[str, str]]:
    tasks: dict[str, dict[str, str]] = {}
    for row in plan.get("whole_day", []):
        code = str(row["code"])
        for day in row["days"]:
            key = task_key(code, str(day))
            tasks[key] = {
                "key": key,
                "code": code,
                "day": str(day),
                "reason": "whole_day",
            }
    for row in plan.get("partial_0728", []):
        code, day = str(row["code"]), str(row["day"])
        key = task_key(code, day)
        tasks[key] = {"key": key, "code": code, "day": day, "reason": "partial_0728"}
    return [tasks[key] for key in sorted(tasks)]


def atomic_json(path: Path, payload: dict[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        os.fchmod(fd, 0o644)
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False, indent=2, allow_nan=False)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
        directory_fd = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def atomic_lines(path: Path, lines: list[str], *, preserve_mode: bool = True) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    mode = (path.stat().st_mode & 0o777) if preserve_mode and path.exists() else 0o644
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        os.fchmod(fd, mode)
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            for line in lines:
                handle.write(line.rstrip("\n"))
                handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
        directory_fd = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def day_range(day: str) -> tuple[int, int]:
    start = datetime.strptime(day, "%Y-%m-%d").replace(tzinfo=KST)
    return int(start.timestamp()), int((start + timedelta(days=1)).timestamp())


def split_day(lines: list[str], day: str) -> tuple[list[str], list[str]]:
    start, end = day_range(day)
    keep, selected = [], []
    for line in lines:
        try:
            ts = int(line.split(",", 1)[0])
        except ValueError:
            keep.append(line)
            continue
        (selected if start <= ts < end else keep).append(line)
    return keep, selected


def replace_day(
    source: Path, backup: Path, day: str, fresh: list[str]
) -> tuple[int, int]:
    original = (
        source.read_text(encoding="utf-8").splitlines() if source.exists() else []
    )
    keep, old_day = split_day(original, day)
    if backup.exists():
        saved = backup.read_text(encoding="utf-8").splitlines()
        if saved != old_day and old_day != fresh:
            # 상태 기록 전 crash로 이미 fresh가 반영된 경우만 차이를 허용한다.
            raise ValueError(f"기존 backup과 현재 {source.name}/{day} 행이 다름")
    else:
        atomic_lines(backup, old_day, preserve_mode=False)
    merged = keep + fresh
    merged.sort(key=lambda line: int(line.split(",", 1)[0]))
    atomic_lines(source, merged)
    return len(old_day), len(fresh)


def restore_day(source: Path, backup: Path, day: str) -> tuple[int, int]:
    current = source.read_text(encoding="utf-8").splitlines() if source.exists() else []
    keep, repaired = split_day(current, day)
    old = backup.read_text(encoding="utf-8").splitlines()
    merged = keep + old
    merged.sort(key=lambda line: int(line.split(",", 1)[0]))
    atomic_lines(source, merged)
    return len(repaired), len(old)


def format_number(value: object) -> str:
    number = float(value)
    return str(int(number)) if number.is_integer() else format(number, ".15g")


class LSClient:
    def __init__(
        self, env_path: Path, max_calls: int | None, caller: str = "repair-w2"
    ):
        _ = env_path
        self.coordinator = Coordinator(caller)
        self.max_calls = max_calls
        self.calls = 0

    def post(
        self, payload: dict[str, object], tr_cont: str, tr: str = "t8452"
    ) -> dict[str, object]:
        if self.max_calls is not None and self.calls >= self.max_calls:
            raise BudgetExhausted
        self.calls += 1
        block = payload.get(f"{tr}InBlock") or {}
        cursor = f"{block.get('cts_date', '')}:{block.get('cts_time', '')}"
        work_unit = f"{block.get('shcode', '')}:{block.get('sdate', '')}:1m"
        try:
            body = self.coordinator.execute(
                tr=tr,
                lane="background-repair/backfill",
                body=payload,
                cursor=cursor,
                work_unit=work_unit,
                continuation=(tr_cont == "Y"),
                timeout=45,
            )
            return json.loads(body.decode())
        except LSCoordinatedHTTPError as exc:
            raise RuntimeError(str(exc)) from None

    def minute_day(
        self, code: str, day: str, exchange: str = "K", tr: str = "t8452"
    ) -> list[str]:
        if tr not in {"t8412", "t8452"}:
            raise ValueError(f"지원하지 않는 LS 분봉 TR: {tr}")
        day8 = day.replace("-", "")
        rows: dict[int, str] = {}
        cts_date = cts_time = ""
        work_unit = f"{code}:{day8}:1m"
        primary_error: BaseException | None = None
        try:
            for _ in range(4):
                request_block = {
                    "shcode": code,
                    "ncnt": 1,
                    "qrycnt": 500,
                    "nday": "0",
                    "sdate": day8,
                    "stime": "",
                    "edate": day8,
                    "etime": "",
                    "cts_date": cts_date,
                    "cts_time": cts_time,
                    "comp_yn": "N",
                    # KRX repair uses its regular session. NXT/F4 and unified
                    # requests retain pre/after trading: a one-character blank
                    # is the documented whole-series selector, not omission.
                    "krx_mmk_gubun": " " if tr == "t8452" and exchange in {"N", "U"} else "Y",
                }
                if tr == "t8452":
                    request_block["exchgubun"] = exchange
                payload = {f"{tr}InBlock": request_block}
                response = self.post(payload, "Y" if cts_date else "N", tr=tr)
                rsp_cd = str(response.get("rsp_cd") or "")
                if rsp_cd and rsp_cd != "00000":
                    rsp_msg = str(response.get("rsp_msg") or "").strip()
                    if (
                        tr == "t8412"
                        and rsp_cd == "00009"
                        and "자료가 없습니다" in rsp_msg
                    ):
                        raise LSNoData(f"LS {tr} rsp_cd={rsp_cd}: {rsp_msg}")
                    raise RuntimeError(f"LS {tr} rsp_cd={rsp_cd}")
                for row in response.get(f"{tr}OutBlock1") or []:
                    if str(row.get("date") or "") != day8:
                        continue
                    raw_payload = json.dumps(
                        row, ensure_ascii=False, sort_keys=True, default=str
                    )
                    try:
                        raw_time = str(row.get("time") or "").zfill(6)
                        local = datetime(
                            int(day8[:4]),
                            int(day8[4:6]),
                            int(day8[6:8]),
                            int(raw_time[:2]),
                            int(raw_time[2:4]),
                            int(raw_time[4:6]),
                            tzinfo=KST,
                        )
                        ts = int(local.timestamp())
                        candidate = ",".join(
                            [
                                str(ts),
                                format_number(row["open"]),
                                format_number(row["high"]),
                                format_number(row["low"]),
                                format_number(row["close"]),
                                format_number(row["jdiff_vol"]),
                            ]
                        )
                    except (KeyError, TypeError, ValueError, OverflowError) as exc:
                        raise ProviderPayloadError(
                            origin=f"LS {tr} OutBlock1",
                            detail=f"unparseable_provider_row:{type(exc).__name__}",
                            raw=raw_payload,
                            work_key=f"{code}:{day}",
                            payload_lines=(raw_payload,),
                        ) from None
                    existing = rows.get(ts)
                    if existing is not None:
                        raise ProviderPayloadError(
                            origin=f"LS {tr} OutBlock1",
                            detail=(
                                "duplicate_identical"
                                if existing == candidate
                                else "duplicate_conflict"
                            ),
                            raw=raw_payload,
                            work_key=f"{code}:{day}",
                            payload_lines=tuple(rows.values()) + (candidate,),
                        )
                    rows[ts] = candidate
                block = response.get(f"{tr}OutBlock") or {}
                next_date = str(block.get("cts_date") or "").strip()
                next_time = str(block.get("cts_time") or "").strip()
                if (
                    not next_date
                    or next_date < day8
                    or (next_date, next_time) == (cts_date, cts_time)
                ):
                    break
                cts_date, cts_time = next_date, next_time
        except BaseException as exc:
            primary_error = exc
            raise
        finally:
            try:
                self.coordinator.complete(tr, "background-repair/backfill", work_unit)
            except Exception as completion_error:
                if primary_error is None:
                    raise
                primary_error.add_note(
                    f"LS coordinator work completion failed: {completion_error}"
                )
        return [rows[ts] for ts in sorted(rows)]


def new_state(plan_path: Path, plan: dict[str, object]) -> dict[str, object]:
    raw = plan_path.read_bytes()
    tasks = plan_tasks(plan)
    return {
        "schema_version": 1,
        "plan_sha256": hashlib.sha256(raw).hexdigest(),
        "created_at": datetime.now(UTC).isoformat(),
        "updated_at": datetime.now(UTC).isoformat(),
        "tasks": tasks,
        "completed": [],
        "preserved": [],
        "source_unavailable": [],
        "store_data_invalid": [],
        "provider_payload_invalid": [],
        "results": {},
        "calls_total": 0,
        "restored": False,
    }


def validate_state_cursors(state: dict[str, object]) -> None:
    tasks = {str(row["key"]) for row in state.get("tasks") or []}
    sets = {
        field: {str(key) for key in state.get(field) or []}
        for field in (
            "completed",
            "preserved",
            "source_unavailable",
            "store_data_invalid",
            "provider_payload_invalid",
        )
    }
    for field, keys in sets.items():
        unknown = keys - tasks
        if unknown:
            raise ValueError(f"W2 {field}에 worklist 밖 key가 있음: {sorted(unknown)}")
    fields = tuple(sets)
    for index, left in enumerate(fields):
        for right in fields[index + 1 :]:
            overlap = sets[left] & sets[right]
            if overlap:
                raise ValueError(f"W2 cursor 중복: {left}/{right}={sorted(overlap)}")


def load_closeout_evidence(path: Path) -> dict[str, dict[str, object]]:
    payload = json.loads(path.read_text(encoding="utf-8"))
    rows = payload.get("tasks") or []
    evidence = {str(row["key"]): row for row in rows}
    if len(evidence) != 8 or len(evidence) != len(rows):
        raise ValueError("W2 closeout evidence는 중복 없는 정확히 8개 task여야 함")
    allowed = {"preserved_no_trade", "preserved_outside_lifecycle", "repair_required"}
    if any(row.get("disposition") not in allowed for row in rows):
        raise ValueError("W2 closeout evidence에 알 수 없는 disposition이 있음")
    return evidence


def selected_day_lines(source: Path, day: str) -> list[str]:
    """Select a KST trading day while refusing unattributed timestamp damage."""

    lines = source.read_text(encoding="utf-8").splitlines() if source.exists() else []
    start, end = day_range(day)
    selected: list[str] = []
    for line_number, line in enumerate(lines, start=1):
        ts = timestamp_prefix(line)
        if ts is None:
            raise LocalStoreDataError(
                origin=str(source),
                detail="unparseable_timestamp",
                line_number=line_number,
                raw=line,
                work_key=f"{source.stem}:{day}",
            )
        if start <= ts < end:
            selected.append(line)
    return selected


def selected_day_fingerprint(source: Path, day: str) -> dict[str, object]:
    selected = selected_day_lines(source, day)
    start, end = day_range(day)
    rows = validate_candle_lines(
        selected,
        origin=str(source),
        error_type=LocalStoreDataError,
        work_key=f"{source.stem}:{day}",
        expected_start=start,
        expected_end=end,
    )
    canonical = "".join(f"{line.rstrip()}\n" for line in selected).encode()
    return {
        "source": str(source),
        "source_sha256": sha256_file(source) if source.exists() else sha256_bytes(b""),
        "day_rows": len(selected),
        "day_sha256": sha256_bytes(canonical),
        "day_first": selected[0] if selected else None,
        "day_last": selected[-1] if selected else None,
        "day_volume": sum(row.volume for row in rows),
    }


def build_closeout_baseline(
    data_root: Path,
    plan_path: Path,
    state_path: Path,
    evidence_path: Path,
) -> dict[str, object]:
    evidence = load_closeout_evidence(evidence_path)
    state = json.loads(state_path.read_text(encoding="utf-8"))
    validate_state_cursors(state)
    state_tasks = {str(row["key"]): row for row in state.get("tasks") or []}
    completed = {str(key) for key in state.get("completed") or []}
    unresolved = sorted(set(state_tasks) - completed)
    if unresolved != sorted(evidence):
        raise ValueError(
            f"동결 입력 불일치: state unresolved={unresolved}, evidence={sorted(evidence)}"
        )
    store = data_root / "candle-store" / "equity" / "krx" / "1m"
    audit_path = data_root / "operations" / "repair-ledger" / "nightly-candle-budget.json"
    return {
        "schema_version": 1,
        "frozen_at": datetime.now(UTC).isoformat(),
        "plan_sha256": sha256_file(plan_path),
        "input_state_sha256": sha256_file(state_path),
        "immutable_v1_audit_sha256": sha256_file(audit_path),
        "evidence_sha256": sha256_file(evidence_path),
        "tasks": {
            key: selected_day_fingerprint(store / f"{row['code']}.csv", str(row["day"]))
            for key, row in sorted(evidence.items())
        },
    }


def verify_closeout_baseline(
    data_root: Path,
    plan_path: Path,
    evidence_path: Path,
    baseline: dict[str, object],
) -> None:
    if baseline.get("plan_sha256") != sha256_file(plan_path):
        raise ValueError("W2 closeout plan hash가 동결 기준과 다름")
    if baseline.get("evidence_sha256") != sha256_file(evidence_path):
        raise ValueError("W2 closeout 공식 원천 fixture hash가 동결 기준과 다름")
    audit_path = data_root / "operations" / "repair-ledger" / "nightly-candle-budget.json"
    if baseline.get("immutable_v1_audit_sha256") != sha256_file(audit_path):
        raise ValueError("W2 immutable v1 감사 원장 hash가 동결 기준과 다름")


def verify_task_baseline(
    data_root: Path,
    task: dict[str, str],
    baseline: dict[str, object],
    *,
    verify_full_source: bool = False,
) -> None:
    expected = (baseline.get("tasks") or {}).get(task["key"])
    if not isinstance(expected, dict):
        raise TypeError(f"W2 closeout baseline에 task가 없음: {task['key']}")
    source = data_root / "candle-store" / "equity" / "krx" / "1m" / f"{task['code']}.csv"
    current = selected_day_fingerprint(source, task["day"])
    if verify_full_source and current["source_sha256"] != expected.get("source_sha256"):
        raise ValueError(f"W2 closeout 원본 전체 hash drift: {task['code']}")
    for field in ("day_rows", "day_sha256", "day_first", "day_last", "day_volume"):
        if current[field] != expected.get(field):
            raise ValueError(f"W2 closeout 원본 drift: {task['key']} field={field}")


def closeout_disposition(
    task: dict[str, str],
    state: dict[str, object],
    evidence: dict[str, dict[str, object]],
) -> str | None:
    row = evidence.get(task["key"])
    result = (state.get("results") or {}).get(task["key"], {})
    if not row or not isinstance(result, dict):
        return None
    saved = str(result.get("closeout_disposition") or "")
    if saved == row["disposition"]:
        return saved
    reason = str(result.get("reason") or "")
    return str(row["disposition"]) if "LS t8452 rsp_cd=00009" in reason else None


def validate_official_day(
    fresh: list[str], evidence: dict[str, object], *, work_key: str | None = None
) -> None:
    if not fresh:
        raise LSNoData("LS t8412 rsp_cd=00000: 분봉 행 0")
    day = str(evidence.get("day") or (work_key or "").partition(":")[2])
    start, end = day_range(day)
    rows = validate_candle_lines(
        fresh,
        origin="LS t8412 OutBlock1",
        error_type=ProviderPayloadError,
        work_key=work_key,
        expected_start=start,
        expected_end=end,
    )
    actual = [
        rows[0].open,
        max(row.high for row in rows),
        min(row.low for row in rows),
        rows[-1].close,
    ]
    expected = [float(value) for value in evidence.get("official_ohlc") or []]
    actual_volume = sum(row.volume for row in rows)
    if actual != expected or actual_volume != int(evidence["official_volume"]):
        raise ValueError(
            f"LS t8412와 KRX 공식 일봉 불일치: ohlc={actual}/{expected}, "
            f"volume={actual_volume}/{evidence['official_volume']}"
        )


def rejected_provider_path(data_root: Path, code: str, day: str) -> Path:
    return data_root / "operations" / "repair-ledger" / "rejected" / "w2" / code / f"{day}.csv"


def preserve_provider_payload(
    data_root: Path, code: str, day: str, lines: tuple[str, ...]
) -> tuple[Path, str]:
    path = rejected_provider_path(data_root, code, day)
    atomic_lines(path, list(lines), preserve_mode=False)
    payload = "".join(f"{line.rstrip()}\n" for line in lines).encode()
    return path, sha256_bytes(payload)


def run_execute(
    data_root: Path,
    env_path: Path,
    plan_path: Path,
    state_path: Path,
    max_calls: int | None,
    evidence_path: Path,
    baseline_path: Path,
) -> int:
    now = datetime.now(KST)
    if now.hour not in SAFE_HOURS:
        print(f"실행 차단: 현재 {now:%H:%M} KST, 허용 창은 04:00~09:00")
        return 2
    store = data_root / "candle-store" / "equity" / "krx" / "1m"
    if not os.access(store, os.W_OK):
        print(
            f"실행 차단: {store}에 원자 파일을 만들 권한이 없음 — 데이터 소유 권한으로 재실행"
        )
        return 2
    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    state = (
        json.loads(state_path.read_text(encoding="utf-8"))
        if state_path.exists()
        else new_state(plan_path, plan)
    )
    validate_state_cursors(state)
    evidence = load_closeout_evidence(evidence_path)
    baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
    verify_closeout_baseline(data_root, plan_path, evidence_path, baseline)
    settled_before_run = (
        set(state.get("completed") or [])
        | set(state.get("preserved") or [])
        | set(state.get("source_unavailable") or [])
        | set(state.get("store_data_invalid") or [])
        | set(state.get("provider_payload_invalid") or [])
    )
    closeout_tasks = [
        task
        for task in state["tasks"]
        if task["key"] not in settled_before_run
        and closeout_disposition(task, state, evidence)
    ]
    closeout_started = bool(
        set(evidence)
        & (
            set(state.get("completed") or [])
            | set(state.get("preserved") or [])
            | set(state.get("source_unavailable") or [])
        )
    )
    # 첫 변경 전에 8건의 일자 hash와 세 종목 전체 파일 hash를 모두 확인한다. 중간
    # crash 뒤 재개할 때는 앞서 고친 다른 일자가 전체 파일 hash를 바꾸므로 남은 일자
    # hash만 다시 확인한다.
    for task in closeout_tasks:
        try:
            verify_task_baseline(
                data_root, task, baseline, verify_full_source=not closeout_started
            )
        except LocalStoreDataError as exc:
            store_data_invalid = set(state.get("store_data_invalid") or [])
            store_data_invalid.add(task["key"])
            state["store_data_invalid"] = sorted(store_data_invalid)
            state["results"][task["key"]] = {
                "status": "store_data_invalid",
                "closeout_disposition": evidence[task["key"]]["disposition"],
                **exc.as_dict(),
            }
            state["updated_at"] = datetime.now(UTC).isoformat()
            atomic_json(state_path, state)
            print(f"실행 차단: {exc} — LS 호출 0건")
            return 3
    atomic_json(state_path, state)
    completed = set(state.get("completed", []))
    preserved = set(state.get("preserved", []))
    source_unavailable = set(state.get("source_unavailable", []))
    store_data_invalid = set(state.get("store_data_invalid", []))
    provider_payload_invalid = set(state.get("provider_payload_invalid", []))
    client = LSClient(env_path, max_calls)
    accounted_calls = 0
    backup_root = data_root / "operations" / "repair-ledger" / "backups" / "w2"
    attempted = fixed = skipped = 0
    for task in state["tasks"]:
        key = task["key"]
        if (
            key in completed
            or key in preserved
            or key in source_unavailable
            or key in store_data_invalid
            or key in provider_payload_invalid
        ):
            continue
        disposition = closeout_disposition(task, state, evidence)
        if disposition in {"preserved_no_trade", "preserved_outside_lifecycle"}:
            attempted += 1
            preserved.add(key)
            state["preserved"] = sorted(preserved)
            state["results"][key] = {
                "status": "preserved",
                "reason": disposition,
                "closeout_disposition": disposition,
                "official_evidence": str(evidence_path),
            }
            state["updated_at"] = datetime.now(UTC).isoformat()
            atomic_json(state_path, state)
            continue
        try:
            tr = "t8412" if disposition == "repair_required" else "t8452"
            fresh = client.minute_day(task["code"], task["day"], tr=tr)
            if tr == "t8412":
                validate_official_day(fresh, evidence[key], work_key=key)
        except BudgetExhausted:
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted_calls
            )
            state["updated_at"] = datetime.now(UTC).isoformat()
            atomic_json(state_path, state)
            break
        except LSNoData as exc:
            attempted += 1
            skipped += 1
            source_unavailable.add(key)
            state["source_unavailable"] = sorted(source_unavailable)
            state["results"][key] = {
                "status": "source_unavailable",
                "reason": str(exc),
                "closeout_disposition": disposition,
                "official_volume": evidence[key].get("official_volume"),
            }
            state["updated_at"] = datetime.now(UTC).isoformat()
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted_calls
            )
            accounted_calls = client.calls
            atomic_json(state_path, state)
            continue
        except ProviderPayloadError as exc:
            attempted += 1
            skipped += 1
            prior = state["results"].get(key, {})
            attempts = (
                int(prior.get("provider_payload_attempts", 0)) + 1
                if isinstance(prior, dict)
                else 1
            )
            rejected_path, rejected_sha256 = preserve_provider_payload(
                data_root, task["code"], task["day"], exc.payload_lines
            )
            terminal = attempts >= PROVIDER_PAYLOAD_RETRY_LIMIT
            if terminal:
                provider_payload_invalid.add(key)
                state["provider_payload_invalid"] = sorted(provider_payload_invalid)
            state["results"][key] = {
                "status": (
                    "provider_payload_invalid"
                    if terminal
                    else "provider_payload_invalid_retryable"
                ),
                "provider_payload_attempts": attempts,
                "provider_payload_retry_limit": PROVIDER_PAYLOAD_RETRY_LIMIT,
                "closeout_disposition": disposition,
                "rejected_path": str(rejected_path.relative_to(data_root)),
                "rejected_sha256": rejected_sha256,
                **exc.as_dict(),
            }
            state["updated_at"] = datetime.now(UTC).isoformat()
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted_calls
            )
            accounted_calls = client.calls
            atomic_json(state_path, state)
            continue
        except RETRYABLE_FETCH_ERRORS as exc:
            attempted += 1
            skipped += 1
            state["results"][key] = {
                "status": "error",
                "reason": str(exc),
                "closeout_disposition": disposition,
            }
            state["updated_at"] = datetime.now(UTC).isoformat()
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted_calls
            )
            accounted_calls = client.calls
            atomic_json(state_path, state)
            continue
        attempted += 1
        source = store / f"{task['code']}.csv"
        current = (
            source.read_text(encoding="utf-8").splitlines() if source.exists() else []
        )
        _, old_day = split_day(current, task["day"])
        if not fresh or len(fresh) < len(old_day):
            skipped += 1
            state["results"][key] = {
                "status": "error",
                "old_rows": len(old_day),
                "fresh_rows": len(fresh),
                "reason": "fresh-empty-or-shorter",
                "closeout_disposition": disposition,
            }
            # 검증 실패는 completed로 잠그지 않는다. 다음 실행에서 다시 시도한다.
            state["updated_at"] = datetime.now(UTC).isoformat()
            state["calls_total"] = int(state.get("calls_total", 0)) + (
                client.calls - accounted_calls
            )
            accounted_calls = client.calls
            atomic_json(state_path, state)
            continue
        backup = backup_root / task["code"] / f"{task['day']}.csv"
        old_rows, fresh_rows = replace_day(source, backup, task["day"], fresh)
        fixed += 1
        completed.add(key)
        state["completed"] = sorted(completed)
        state["results"][key] = {
            "status": "fixed",
            "old_rows": old_rows,
            "fresh_rows": fresh_rows,
            "backup": str(backup),
            "source_tr": tr,
            "closeout_disposition": disposition,
        }
        state["updated_at"] = datetime.now(UTC).isoformat()
        state["calls_total"] = int(state.get("calls_total", 0)) + (
            client.calls - accounted_calls
        )
        accounted_calls = client.calls
        atomic_json(state_path, state)
    resolved = completed | preserved
    remaining = len(state["tasks"]) - len(resolved)
    pending = (
        remaining
        - len(source_unavailable - resolved)
        - len(provider_payload_invalid - resolved)
        - len(store_data_invalid - resolved)
    )
    print(
        f"W2 run: attempted={attempted} fixed={fixed} skipped={skipped} "
        f"fixed_total={len(completed)} preserved_total={len(preserved)} "
        f"resolved={len(resolved)}/{len(state['tasks'])} remaining={remaining} "
        f"source_unavailable={len(source_unavailable)} "
        f"store_data_invalid={len(store_data_invalid)} "
        f"provider_payload_invalid={len(provider_payload_invalid)} pending={pending}"
    )
    return 0 if remaining == 0 else 3


def run_restore(data_root: Path, state_path: Path) -> int:
    state = json.loads(state_path.read_text(encoding="utf-8"))
    validate_state_cursors(state)
    tasks = {task["key"]: task for task in state["tasks"]}
    restored = 0
    for key in reversed(state.get("completed", [])):
        task = tasks[key]
        source = data_root / "candle-store" / "equity" / "krx" / "1m" / f"{task['code']}.csv"
        backup = (
            data_root
            / "operations"
            / "repair-ledger"
            / "backups"
            / "w2"
            / task["code"]
            / f"{task['day']}.csv"
        )
        restore_day(source, backup, task["day"])
        restored += 1
    state["restored"] = True
    state["restored_at"] = datetime.now(UTC).isoformat()
    atomic_json(state_path, state)
    print(f"W2 restore: {restored} code-day 복원")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="W2 KRX 분봉 유계·재개 수리")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--execute", action="store_true")
    mode.add_argument("--restore", action="store_true")
    mode.add_argument("--freeze-closeout", action="store_true")
    parser.add_argument("--data-root", type=Path, default=DEFAULT_DATA_ROOT)
    parser.add_argument("--env-file", type=Path, default=DEFAULT_ENV)
    parser.add_argument("--plan", type=Path)
    parser.add_argument("--state", type=Path)
    parser.add_argument(
        "--closeout-evidence", type=Path, default=DEFAULT_CLOSEOUT_EVIDENCE
    )
    parser.add_argument("--closeout-baseline", type=Path)
    parser.add_argument(
        "--max-calls",
        type=int,
        help="operator가 명시한 실행에만 적용하는 취소 guard; 생략 시 call-count 제한 없음",
    )
    args = parser.parse_args()
    data_root = args.data_root.resolve()
    plan_path = args.plan or data_root / "operations" / "repair-ledger" / "w2-verify-worklist.json"
    state_path = args.state or data_root / "operations" / "repair-ledger" / "w2-repair-state.json"
    evidence_path = args.closeout_evidence.resolve()
    baseline_path = args.closeout_baseline or (
        data_root / "operations" / "repair-ledger" / "w2-closeout-baseline-20260828.json"
    )
    if args.restore:
        return run_restore(data_root, state_path)
    if args.freeze_closeout:
        payload = build_closeout_baseline(
            data_root, plan_path, state_path, evidence_path
        )
        if baseline_path.exists():
            existing = json.loads(baseline_path.read_text(encoding="utf-8"))
            verify_closeout_baseline(data_root, plan_path, evidence_path, existing)
            for task in plan_tasks(json.loads(plan_path.read_text(encoding="utf-8"))):
                if task["key"] in (existing.get("tasks") or {}):
                    verify_task_baseline(data_root, task, existing)
            print(f"W2 closeout baseline: 기존 동결값 일치 {baseline_path}")
            return 0
        atomic_json(baseline_path, payload)
        print(f"W2 closeout baseline: 8건 동결 {baseline_path}")
        return 0
    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    tasks = plan_tasks(plan)
    max_calls = args.max_calls
    summary = plan.get("summary", {})
    print(
        f"W2 plan: tasks={len(tasks)} whole={summary.get('whole_day_code_days')} "
        f"partial={summary.get('partial_0728_codes')} operator_max_calls={max_calls}"
    )
    if not args.execute:
        state = json.loads(state_path.read_text(encoding="utf-8"))
        validate_state_cursors(state)
        evidence = load_closeout_evidence(evidence_path)
        settled = (
            set(state.get("completed") or [])
            | set(state.get("preserved") or [])
            | set(state.get("source_unavailable") or [])
            | set(state.get("store_data_invalid") or [])
            | set(state.get("provider_payload_invalid") or [])
        )
        pending = [
            (task["key"], closeout_disposition(task, state, evidence))
            for task in state["tasks"]
            if task["key"] not in settled
        ]
        counts: dict[str, int] = {}
        for _, disposition in pending:
            label = disposition or "standard_t8452"
            counts[label] = counts.get(label, 0) + 1
        print(
            f"W2 closeout dry-run: {json.dumps(counts, ensure_ascii=False, sort_keys=True)}"
        )
        print("DRY-RUN: 네트워크 0건 · 원본/상태/동결값 쓰기 0건")
        return 0
    if max_calls is not None and max_calls < 1:
        print("--max-calls는 양의 정수여야 함")
        return 2
    if not baseline_path.exists():
        print(
            f"실행 차단: closeout baseline 없음 — 먼저 --freeze-closeout: {baseline_path}"
        )
        return 2
    return run_execute(
        data_root,
        args.env_file,
        plan_path,
        state_path,
        max_calls,
        evidence_path,
        baseline_path,
    )


if __name__ == "__main__":
    raise SystemExit(main())
