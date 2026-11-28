#!/usr/bin/env python3
"""NXT 일일 증분 파이프 (A4) — 상주 데몬.

매일 **20:35 KST 이후** 1회:
  1) `nxt-archive.py` 서브프로세스 실행 — 이미 받은 날짜는 스킵하므로 증분 =
     거래일 목록 page walk + 신규 거래일당 1콜(결번 날짜 자동 회복 내장).
  2) `nxt-roster-build.py` 로 `candle-store/nxt/_roster.json` 재생성(원자 교체)
     → 코어엔진 A1 로스터 게이트의 mtime 캐시가 자동 반영.
  3) **존재 검증 리컨사일**: 최신 거래일 D(와 D-1)의 원천 행 vs
     `candle-store/nxt/D/*.csv` 대조. 목적은 감시이지 수리가 아니다 —
     **candle-store CSV 를 이 프로세스는 절대 쓰지 않는다**(엔진 per-file 락은
     프로세스 내 tokio 락이라 교차 프로세스 쓰기는 원천적으로 비동기화, 20:30~04:00
     NXT 갱신기 창과 정면 충돌). 결과는 `<archive>/_reconcile-latest.json` + warn 로그.
       - 값 충돌(종가 >0.5원 차 / 거래량 불일치): warn 만. **주의**: 아카이브는
         원시가·스토어는 수정주가라 기업행위 소급 후에는 정당한 차이가 난다 —
         충돌 수의 급증만 신호로 본다.
       - 원천에 없는데 스토어에 있는 행(유령 행 재발): warn.
       - 원천에 있는데 스토어에 없는 행: 카운트만(그 코드는 정의상 로스터 포함이라
         엔진 LS 갱신기가 채운다).

실패 시: 런 단위 30분 × 2^n 백오프 3회, 그래도 실패면 다음날 재시도로 자연 회복
(아카이버 자체도 요청 단위 지수 백오프를 갖는다). 시각은 KST 고정 오프셋(UTC+9)
산술로 계산한다 — KST 는 DST 가 없어 이것이 정의다(tzdata 불필요, slim 컨테이너
에서 TZ 설정 없이 동작).

사용:
    python3 scripts/nxt-archive-daily.py                  # 상주(다음 20:35 대기)
    python3 scripts/nxt-archive-daily.py --once           # 지금 1회 돌고 종료
    python3 scripts/nxt-archive-daily.py \
      --archive-root /app/data/archive --candle-root /app/data/candle-store
N1 D-1: calendar raw/walk/candidate are written by nxt-archive.py; this
daemon still never writes candle CSV. Calendar absence remains unverified.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import subprocess
import sys
import time
from contextlib import suppress
from datetime import datetime, timedelta, timezone

KST = timezone(timedelta(hours=9))
FIRE_HH, FIRE_MM = 20, 35  # NXT 애프터마켓(~20:00) 마감 + 원천 집계 여유
RETRY_BASE_SECONDS = 30 * 60
RETRY_MAX = 3
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
REPOSITORY_ROOT = os.path.dirname(SCRIPT_DIR)
DEFAULT_ARCHIVE_ROOT = os.path.join(REPOSITORY_ROOT, "data", "nxt-archiver", "archive")
DEFAULT_CANDLE_ROOT = os.path.join(REPOSITORY_ROOT, "data", "candle-store", "equity")
DEFAULT_DIAGNOSTICS_ROOT = os.path.join(
    REPOSITORY_ROOT, "data", "diagnostics", "nxt-archiver"
)


def log(msg: str) -> None:
    print(f"[{datetime.now(KST).strftime('%Y-%m-%d %H:%M:%S')} KST] {msg}", flush=True)


def seconds_until_next_fire(now: datetime) -> float:
    fire = now.replace(hour=FIRE_HH, minute=FIRE_MM, second=0, microsecond=0)
    if fire <= now:
        fire += timedelta(days=1)
    return (fire - now).total_seconds()


class _ShutdownRequested(Exception):
    pass


_stopping = False
_child: subprocess.Popen | None = None


def _request_shutdown(_signum, _frame) -> None:
    global _stopping
    _stopping = True
    if _child is not None:
        with suppress(ProcessLookupError):
            _child.terminate()


def _check_shutdown() -> None:
    if _stopping:
        raise _ShutdownRequested


def _interruptible_sleep(seconds: float) -> None:
    deadline = time.monotonic() + seconds
    while (remaining := deadline - time.monotonic()) > 0:
        _check_shutdown()
        time.sleep(min(0.25, remaining))
    _check_shutdown()


def run_step(cmd: list[str]) -> None:
    global _child
    _check_shutdown()
    log(f"실행: {' '.join(cmd)}")
    with subprocess.Popen(cmd, start_new_session=True) as child:
        _child = child
        try:
            while not _stopping:
                try:
                    child.wait(timeout=0.25)
                except subprocess.TimeoutExpired:
                    continue
                break
            if _stopping:
                # A signal can arrive before Popen has published the child.
                with suppress(ProcessLookupError):
                    child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    with suppress(ProcessLookupError):
                        child.kill()
                    child.wait()
                raise _ShutdownRequested
        finally:
            _child = None
    # nxt-archive.py 는 부분 실패 시 exit 1 — 이미 받은 날짜는 남으므로 재시도 대상.
    if child.returncode != 0:
        raise RuntimeError(f"{cmd[1] if len(cmd) > 1 else cmd[0]} exit={child.returncode}")


def read_store_daily_rows(store_dir: str, code: str) -> dict[int, tuple[float, float]]:
    """nxt/D/{code}.csv → {ts: (close, volume)}. 파일 없음/깨진 행은 빈 값."""
    path = os.path.join(store_dir, f"{code}.csv")
    out: dict[int, tuple[float, float]] = {}
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                parts = line.strip().split(",")
                if len(parts) not in (6, 10):
                    continue
                try:
                    out[int(parts[0])] = (float(parts[4]), float(parts[5]))
                except ValueError:
                    continue
    except OSError:
        pass
    return out


def day_utc_midnight_ts(day: str) -> int:
    """일봉 ts 규약 = 그 날짜의 UTC 자정 epoch(코어엔진 candle_store 와 동일)."""
    return int(datetime.strptime(day, "%Y%m%d").replace(tzinfo=timezone.utc).timestamp())


def reconcile(archive_root: str, candle_root: str, days: list[str]) -> dict:
    """최신 거래일들의 원천 vs 스토어 존재 검증. 어떤 파일도 고치지 않는다."""
    raw_dir = os.path.join(archive_root, "raw")
    store_dir = os.path.join(candle_root, "nxt", "D")
    result: dict = {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "checked_days": days,
        "value_mismatch": 0,
        "missing_in_store": 0,
        "ghost_rows": 0,
        "mismatch_examples": [],
        "ghost_examples": [],
        "note": (
            "값 충돌은 원시가(원천) vs 수정주가(스토어) 차이일 수 있어 warn 전용이다. "
            "거래량은 소스 간 집계 차가 상시 존재해(실측 2026-08-13: LS 가 그리드보다 "
            "0.002~0.03% 큼, 201/600코드) 상대 0.1% 초과만 충돌로 센다. "
            "유령 행 = 원천에 없는 코드의 스토어 행(재발 감시가 이 파이프의 1차 목적)."
        ),
    }
    mismatch_warned = 0
    ghost_warned = 0
    for day in days:
        path = os.path.join(raw_dir, f"bt_{day}.json")
        try:
            with open(path, encoding="utf-8") as f:
                payload = json.load(f)
        except (OSError, json.JSONDecodeError) as e:
            log(f"reconcile: {day} 원본 읽기 실패({e}) — 건너뜀")
            continue
        ts = day_utc_midnight_ts(day)
        src: dict[str, tuple[float, float]] = {}
        listed: set[str] = set()  # 그날 그리드에 실린 전 코드(무체결 포함)
        for row in payload.get("brdinfoTimeList") or []:
            c = str(row.get("isuSrdCd") or "").strip()
            if len(c) == 7 and c[0] == "A":
                listed.add(c[1:])
                try:
                    vol = float(row.get("accTdQty") or 0)
                except (TypeError, ValueError):
                    vol = 0.0
                if vol > 0:  # 값 대조는 체결이 있던 코드만(무체결 편입은 대조 불가)
                    src[c[1:]] = (float(row.get("curPrc") or 0), vol)
        # 원천 → 스토어 방향: 값 대조 + 결손 카운트. 거래량은 소스 간 상시 미세차
        # (LS 집계 > 그리드 집계, 실측 0.002~0.03%)가 있어 상대 0.1% 초과만 충돌.
        for code, (close, vol) in src.items():
            rows = read_store_daily_rows(store_dir, code)
            if ts not in rows:
                result["missing_in_store"] += 1
                continue
            s_close, s_vol = rows[ts]
            vol_off = abs(s_vol - vol) > max(vol, 1.0) * 0.001
            if abs(s_close - close) > 0.5 or vol_off:
                result["value_mismatch"] += 1
                if mismatch_warned < 20:
                    mismatch_warned += 1
                    ex = f"{day} {code}: store(c={s_close},v={s_vol}) vs src(c={close},v={vol})"
                    result["mismatch_examples"].append(ex)
                    log(f"reconcile 값 충돌(warn-only, 덮지 않음): {ex}")
        # 스토어 → 원천 방향: 유령 행 = 그날 그리드에 **아예 실리지 않은** 코드의
        # 그날 스토어 행. 무체결 편입 코드의 0-거래량 자리 행(실측 437730 등)은
        # 원천에 코드가 있으므로 유령이 아니다.
        try:
            store_codes = [
                f[:-4] for f in os.listdir(store_dir) if f.endswith(".csv")
            ]
        except OSError:
            store_codes = []
        for code in store_codes:
            if code in listed:
                continue
            if ts in read_store_daily_rows(store_dir, code):
                result["ghost_rows"] += 1
                if ghost_warned < 20:
                    ghost_warned += 1
                    ex = f"{day} {code}"
                    result["ghost_examples"].append(ex)
                    log(f"reconcile 유령 행: {ex} — 원천에 없는데 스토어에 있음")
    out_path = os.path.join(archive_root, "_reconcile-latest.json")
    tmp = out_path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(result, f, ensure_ascii=False, indent=1)
    os.replace(tmp, out_path)
    log(
        f"reconcile: days={days} mismatch={result['value_mismatch']} "
        f"missing={result['missing_in_store']} ghost={result['ghost_rows']} → {out_path}"
    )
    return result


def latest_archived_days(archive_root: str, n: int) -> list[str]:
    raw_dir = os.path.join(archive_root, "raw")
    try:
        days = sorted(
            f[3:11]
            for f in os.listdir(raw_dir)
            if f.startswith("bt_") and f.endswith(".json") and len(f) == 16
        )
    except OSError:
        return []
    return days[-n:]


def load_state(path: str) -> dict:
    """Read a local JSON object without exposing archive parse errors."""
    try:
        with open(path, encoding="utf-8") as source:
            value = json.load(source)
    except (OSError, json.JSONDecodeError):
        return {}
    return value if isinstance(value, dict) else {}


def write_status(
    diagnostics_root: str,
    archive_root: str,
    status: str,
    *,
    last_success_at: str | None = None,
    next_run_at: str | None = None,
    error_count: int = 0,
) -> None:
    """Atomically publish only the sanitized NXT owner status contract.

    The archive checkpoint contains the source URL and raw error strings, so it
    is never exposed directly. The exchange-provided latest trading day is
    copied as the holiday-aware freshness expectation.
    """
    archive_state = load_state(os.path.join(archive_root, "_archive.json"))
    latest = latest_archived_days(archive_root, 1)
    target = os.path.join(diagnostics_root, "status.json")
    previous = load_state(target)
    payload = {
        "schema_version": 1,
        "status": status,
        "updated_at": datetime.now(timezone.utc).isoformat(),
        "expected_latest_trading_day": str(
            archive_state.get("expected_latest_trading_day") or ""
        ),
        "latest_archived_trading_day": latest[-1] if latest else "",
        "error_count": max(0, int(error_count)),
    }
    stable_success = last_success_at or str(previous.get("last_success_at") or "")
    if stable_success:
        payload["last_success_at"] = stable_success
    if next_run_at:
        payload["next_run_at"] = next_run_at
    os.makedirs(diagnostics_root, mode=0o750, exist_ok=True)
    temporary = target + ".tmp"
    with open(temporary, "w", encoding="utf-8") as output:
        json.dump(payload, output, ensure_ascii=False, separators=(",", ":"))
        output.flush()
        os.fsync(output.fileno())
    os.chmod(temporary, 0o640)
    os.replace(temporary, target)


def run_once(archive_root: str, candle_root: str, diagnostics_root: str) -> None:
    _check_shutdown()
    roster_path = os.path.join(candle_root, "nxt", "_roster.json")
    write_status(diagnostics_root, archive_root, "running")
    # 1) 증분 아카이브(기존 날짜 스킵 = 거래일 목록 1콜 + 신규 거래일당 1콜).
    run_step([sys.executable, os.path.join(SCRIPT_DIR, "nxt-archive.py"), "--out", archive_root])
    # 2) 로스터 재생성(원자 교체 → 엔진 게이트 자동 반영).
    run_step(
        [
            sys.executable,
            os.path.join(SCRIPT_DIR, "nxt-roster-build.py"),
            "--archive",
            archive_root,
            "--roster",
            roster_path,
        ]
    )
    # 3) 존재 검증(최신 2거래일, warn-only).
    _check_shutdown()
    reconcile_result = reconcile(
        archive_root, candle_root, latest_archived_days(archive_root, 2)
    )
    write_status(
        diagnostics_root,
        archive_root,
        "idle",
        last_success_at=datetime.now(timezone.utc).isoformat(),
        error_count=int(reconcile_result.get("error_count") or 0),
    )


# Retained for P4 removal/offline compatibility; the daemon no longer calls this.
def wait_with_rule_refresh(seconds: float, archive_root: str) -> None:
    # Official HTTP collection is independent of archive/walk success. Existing
    # local legacy projection checks retain their separate 30-second cadence.
    import nxt_calendar
    import official_calendar
    from pathlib import Path
    root = Path(archive_root).parent
    contract = Path(os.environ.get("CANDLE_SLOT_CONTRACT_DIR", str(Path(SCRIPT_DIR).parent / "apps/open-trading-api/contracts"))) / "candle-slot-contract.json"
    deadline = time.monotonic() + seconds
    previous = None
    next_official = 0.0
    while True:
        if time.monotonic() >= next_official:
            official_calendar.safe_refresh(root, contract)
            next_official = time.monotonic() + official_calendar.REFRESH_SECONDS
        try:
            evidence = nxt_calendar.projection_evidence(root, contract)
            candidate = root / "calendar-candidate.json"
            cutover = nxt_calendar.rule_cutover_path(root)
            identity = nxt_calendar.digest(nxt_calendar.encode(evidence) + (candidate.read_bytes() if candidate.exists() else b"") + (cutover.read_bytes() if cutover.exists() else b""))
            if identity != previous:
                nxt_calendar.refresh_rule_projection(root, contract)
                previous = identity
        except Exception as error:
            log(f"규정 달력 투영 실패 — 이전 원장 유지: {type(error).__name__}")
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return
        time.sleep(min(30, remaining))


def main() -> int:
    global _stopping
    _stopping = False
    signals = (signal.SIGTERM, signal.SIGINT)
    handlers = {sig: signal.signal(sig, _request_shutdown) for sig in signals}
    try:
        return _run()
    except _ShutdownRequested:
        log("종료 신호 처리 완료")
        return 0
    finally:
        for sig, handler in handlers.items():
            signal.signal(sig, handler)


def _run() -> int:
    ap = argparse.ArgumentParser(description="NXT 일일 증분 파이프(상주 데몬)")
    ap.add_argument("--archive-root", default=DEFAULT_ARCHIVE_ROOT, help="NXT 원천 archive 루트")
    ap.add_argument("--candle-root", default=DEFAULT_CANDLE_ROOT, help="공용 equity candle-store 루트")
    ap.add_argument(
        "--diagnostics-root",
        default=DEFAULT_DIAGNOSTICS_ROOT,
        help="sanitized 상태 파일 전용 루트",
    )
    ap.add_argument("--once", action="store_true", help="지금 1회 실행하고 종료")
    a = ap.parse_args()

    if a.once:
        try:
            run_once(a.archive_root, a.candle_root, a.diagnostics_root)
            return 0
        except _ShutdownRequested:
            raise
        # 원문 오류는 상태 DTO에 쓰지 않고 프로세스 로그로만 전달한다.
        except Exception:
            write_status(a.diagnostics_root, a.archive_root, "degraded", error_count=1)
            raise

    log(
        f"상주 시작 — 매일 {FIRE_HH:02d}:{FIRE_MM:02d} KST, "
        f"archive_root={a.archive_root}, candle_root={a.candle_root}"
    )
    while True:
        _check_shutdown()
        wait = seconds_until_next_fire(datetime.now(KST))
        next_run = datetime.now(timezone.utc) + timedelta(seconds=wait)
        write_status(
            a.diagnostics_root,
            a.archive_root,
            "waiting",
            next_run_at=next_run.isoformat(),
        )
        log(f"다음 실행까지 {wait / 3600:.1f}시간 대기")
        _interruptible_sleep(wait)  # P3: no C1 scheduler during archive wait.
        for attempt in range(RETRY_MAX + 1):
            try:
                run_once(a.archive_root, a.candle_root, a.diagnostics_root)
                break
            except _ShutdownRequested:
                raise
            except Exception as e:  # noqa: BLE001 — 데몬은 죽지 않고 백오프한다
                if attempt >= RETRY_MAX:
                    write_status(
                        a.diagnostics_root,
                        a.archive_root,
                        "degraded",
                        error_count=attempt + 1,
                    )
                    log(f"실패({e}) — 재시도 소진, 내일 자연 회복")
                    break
                backoff = RETRY_BASE_SECONDS * (2**attempt)
                write_status(
                    a.diagnostics_root,
                    a.archive_root,
                    "degraded",
                    next_run_at=(
                        datetime.now(timezone.utc) + timedelta(seconds=backoff)
                    ).isoformat(),
                    error_count=attempt + 1,
                )
                log(f"실패({e}) — {backoff / 60:.0f}분 후 재시도 ({attempt + 1}/{RETRY_MAX})")
                _interruptible_sleep(backoff)  # P3: no C1 scheduler during retry.


if __name__ == "__main__":
    sys.exit(main())
