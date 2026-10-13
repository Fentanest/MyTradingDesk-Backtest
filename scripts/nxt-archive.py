#!/usr/bin/env python3
"""넥스트레이드(NXT) 일별 종목 시세 아카이버.

N1 D-1: 보존한 calendar-raw 및 완료 page-walk만 NXT 독립 달력의
입력이다. 부재는 휴장 증거가 아니다. nxt_calendar.py가 원자 저장을 맡는다.
KRX 규정 투영 입력은 같은 야간 실행에서 krx_calendar의 공식 조회로 갱신한다.
KRX 휴장일을 NXT에 복사하거나 공지 제목에서 거래시간을 추정하지 않는다.

왜 이게 있나
------------
NXT 축 히스토리를 주는 원천이 **여기 하나뿐**이다(2026-08-17 전수 조사).
- LS `t8451 exchgubun=N` 은 **현재 편입 종목만** 준다. 편출된 종목은 과거 구간까지
  통째로 0행이다(빈/정지 종목 16개 프로브 16/16 이 `rsp_cd 00000` + "해당자료가
  없습니다." + rows=0).
- KRX 공식 OpenAPI(data-dbg.krx.co.kr)에는 NXT 서비스가 **없다**(후보 57개 전수 404).
  주식 일별매매정보는 KRX 축 단독이다 — 통합이라면 고저가가 양 거래소를 포괄해야
  하는데 20260814 하루에만 371건이 NXT 봉 밖으로 벗어난다.
- KRX 정보데이터시스템(data.krx.co.kr)의 통계 화면은 회원제 전환으로 로그인 벽 뒤다.
- KIS 마스터에는 NXT 거래 여부 필드 자체가 없다.

그래서 거래소 본인이 공개하는 이 그리드가 유일한 길이다. 값이 진짜 NXT 것이라는
직접 증거: 000050(경방) 2025-07-01 원천 = (7680, 7880, 7670, 7690, 19076) 이고
우리 `candle-store/nxt/D/000050.csv` 의 같은 날 행과 **5/5 완전 일치**한다. 같은 날
KRX 값은 (7700, 7890, 7700, 7750, 39524) 로 다르다.

**아카이브를 서두르는 이유**: 이 엔드포인트는 문서·약관·레이트리밋 고지가 없는
내부 그리드다. 넥스트레이드는 유료 정보포털(portal.nextrade.co.kr)을 따로 운영하고,
KRX 정보데이터시스템은 실제로 2025-12~2026-01 공지 후 회원제 벽을 세웠다. 같은 일이
여기서 일어나면 **개장일부터의 과거는 영영 못 받는다.** 원본 JSON 을 먼저 통째로
남겨 두고, 가공은 로컬 아카이브에서 한다.

예의
----
- 요청 간격 기본 1.0초(`--sleep`). 재시도는 지수 백오프.
- User-Agent 에 용도와 연락처를 밝힌다. 브라우저 사칭·헤더 위조를 하지 않는다.
- 조회 전용. 로그인·회원가입·쓰기 요청을 하지 않는다.
- 이미 받은 날짜는 건너뛴다(`--force` 로만 덮어씀) — 재실행이 원천을 다시 때리지 않는다.

산출물
------
`<out>/raw/bt_YYYYMMDD.json`  원천 응답 원문(가공 없음)
`<out>/_archive.json`         진행 상태(재개용)

사용
----
    python3 scripts/nxt-archive.py                 # 전 거래일
    python3 scripts/nxt-archive.py --since 20260701
    python3 scripts/nxt-archive.py --status        # 진행만 출력
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path
import nxt_calendar

BASE = "https://www.nextrade.co.kr"
LIST_URL = BASE + "/brdinfoTime/brdinfoTimeList.do"
DAYS_URL = BASE + "/dailyInfo/dailyInfoList.do"
REFERER = BASE + "/menu/transactionStatusDaily/menuList.do"
UA = "mytradingdesk-archiver/1.0 (NXT daily OHLCV archive; contact choiks0515@gmail.com)"

DEFAULT_OUT = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "data", "nxt-archiver", "archive",
)

# 그리드 한 페이지에 하루 전종목이 다 들어가는 크기. 실측 최대 642종목(20260630).
PAGE_UNIT = 3000


def post(url: str, body: dict, timeout: int = 30) -> tuple[bytes, dict]:
    data = urllib.parse.urlencode(body).encode()
    req = urllib.request.Request(
        url,
        data=data,
        headers={
            "User-Agent": UA,
            "Accept": "application/json, text/javascript, */*; q=0.01",
            "Content-Type": "application/x-www-form-urlencoded; charset=UTF-8",
            "X-Requested-With": "XMLHttpRequest",
            "Referer": REFERER,
        },
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read()
        return raw, json.loads(raw)


def post_retry(url: str, body: dict, tries: int = 4) -> tuple[bytes, dict]:
    last: Exception | None = None
    for i in range(tries):
        try:
            return post(url, body)
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError, OSError) as e:
            last = e
            if i == tries - 1:
                break
            # 지수 백오프 — 상대 서버가 흔들릴 때 더 세게 때리지 않는다.
            time.sleep(2.0 * (2**i))
    raise RuntimeError(f"{url} 실패: {last}")


def trading_days(calendar_root: Path, until: str, delay: float = 1.0) -> tuple[list[str], dict]:
    """Complete raw page walk proves listed opens only, never absent closures."""
    manifest = nxt_calendar.walk(calendar_root, DAYS_URL, post_retry, PAGE_UNIT,
                                 lambda: time.sleep(delay), "20250304", until)
    return sorted(nxt_calendar.replay(calendar_root, manifest)), manifest


def fetch_day(day: str) -> tuple[bytes, dict]:
    return post_retry(
        LIST_URL,
        {
            "pageIndex": 1,
            "pageUnit": PAGE_UNIT,
            "scAggDd": day,
            "scMktId": "",
            "searchKeyword": "",
        },
    )


def load_state(path: str) -> dict:
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, json.JSONDecodeError):
        return {}


def save_state(path: str, state: dict) -> None:
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(state, f, ensure_ascii=False, indent=1)
    os.replace(tmp, path)


def main() -> int:
    ap = argparse.ArgumentParser(description="넥스트레이드 일별 종목 시세 아카이버")
    ap.add_argument("--out", default=DEFAULT_OUT, help="아카이브 루트")
    ap.add_argument("--since", default="", help="이 날짜(YYYYMMDD) 이후만")
    ap.add_argument("--sleep", type=float, default=1.0, help="요청 간격(초)")
    ap.add_argument("--force", action="store_true", help="이미 받은 날짜도 다시 받는다")
    ap.add_argument("--status", action="store_true", help="진행 상태만 출력하고 끝낸다")
    ap.add_argument("--calendar-only", action="store_true", help="달력 원응답과 후보만 갱신")
    ap.add_argument("--calendar-until", default=datetime.now(nxt_calendar.KST).strftime("%Y%m%d"))
    ap.add_argument("--calendar-evidence", default="", help="검증된 공휴일·공지 manifest")
    ap.add_argument("--contract", default=str(Path(os.environ.get("CANDLE_SLOT_CONTRACT_DIR", str(Path(__file__).resolve().parents[1] / "apps/open-trading-api/contracts"))) / "candle-slot-contract.json"))
    a = ap.parse_args()

    raw_dir = os.path.join(a.out, "raw")
    state_path = os.path.join(a.out, "_archive.json")

    if a.status:
        st = load_state(state_path)
        have = len(os.listdir(raw_dir)) if os.path.isdir(raw_dir) else 0
        print(json.dumps({"받은_날짜수": have, **st}, ensure_ascii=False, indent=1))
        return 0

    os.makedirs(raw_dir, exist_ok=True)
    calendar_root = Path(a.out).parent
    days, walk_manifest = trading_days(calendar_root, a.calendar_until, a.sleep)
    evidence_path = Path(a.calendar_evidence) if a.calendar_evidence else calendar_root / "calendar-evidence.json"
    evidence = (json.loads(evidence_path.read_bytes()) if a.calendar_evidence
                else nxt_calendar.projection_evidence(calendar_root, Path(a.contract)))
    if not a.calendar_evidence:
        import krx_calendar
        evidence = krx_calendar.refresh(calendar_root, evidence)
    calendar_candidate = nxt_calendar.candidate(calendar_root, walk_manifest, evidence, Path(a.contract))
    nxt_calendar.atomic(calendar_root / "calendar-backfill.json", nxt_calendar.encode(
        nxt_calendar.backfill_manifest(calendar_candidate, walk_manifest, evidence)))
    if a.calendar_only:
        print(json.dumps({"walk_id": walk_manifest["walk_id"], "days": len(days), "end_proof": walk_manifest["end_proof"]}))
        return 0
    expected_latest_trading_day = days[-1]
    if a.since:
        days = [d for d in days if d >= a.since]

    state = load_state(state_path)
    state.update(
        {
            "running": True,
            "started_at": datetime.now(timezone.utc).isoformat(),
            "total_days": len(days),
            "source": LIST_URL,
            # The exchange's own business-day list, not weekday arithmetic,
            # is the freshness authority consumed by the S1 diagnostics owner.
            "expected_latest_trading_day": expected_latest_trading_day,
        }
    )
    done = 0
    records = 0
    errors: list[str] = []
    save_state(state_path, state)

    for i, day in enumerate(days, 1):
        path = os.path.join(raw_dir, f"bt_{day}.json")
        if os.path.exists(path) and not a.force:
            done += 1
            continue
        try:
            raw, res = fetch_day(day)
        except RuntimeError as e:
            errors.append(f"{day}: {e}")
            print(f"  [{i}/{len(days)}] {day} 실패 — {e}", flush=True)
            continue
        rows = res.get("brdinfoTimeList") or []
        tmp = path + ".tmp"
        with open(tmp, "wb") as f:
            f.write(raw)
        os.replace(tmp, path)
        done += 1
        records += len(rows)
        if i % 20 == 0 or i == len(days):
            print(f"  [{i}/{len(days)}] {day} rows={len(rows)} 누적={records:,}", flush=True)
            state.update({"done": done, "records": records, "errors": errors[-20:], "current": day})
            save_state(state_path, state)
        time.sleep(a.sleep)

    state.update(
        {
            "running": False,
            "finished_at": datetime.now(timezone.utc).isoformat(),
            "done": done,
            "records": records,
            "errors": errors[-50:],
            "error_count": len(errors),
        }
    )
    save_state(state_path, state)
    print(f"완료: {done}/{len(days)}일, {records:,}레코드, 실패 {len(errors)}건 → {raw_dir}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
