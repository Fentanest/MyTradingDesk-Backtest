#!/usr/bin/env python3
"""NXT 로스터 빌더 — 아카이브 원본에서 `candle-store/nxt/_roster.json` 재생성.

왜 이게 있나
------------
코어엔진의 NXT 로스터 게이트(candle_store::nxt_roster_verdict, A1)는 "이 종목이
넥스트레이드에서 **한 번이라도** 체결이 집계된 적 있는가"를 단정하는 유일한
근거로 이 파일을 읽는다. LS `t8451 exchgubun=N` 은 현재 편입 종목만 서빙해
편출 종목의 과거를 판정할 수 없으므로(scripts/nxt-archive.py 모듈 주석 참조),
거래소 공개 일별 원천을 통째로 훑은 아카이브(raw/bt_*.json)가 원천이다.

입력:  <archive>/raw/bt_YYYYMMDD.json  (nxt-archive.py 산출, 가공 없는 원문)
출력:  <roster>  (기본 candle-store/nxt/_roster.json) — tmp + os.replace 원자 쓰기
        → 엔진의 mtime+len 캐시가 다음 stat 에서 자동 반영한다.

스키마(기존 파일과 동일):
    source / note / generated_at / covers_to / count / current_count /
    codes: { "000660": {first, last, days, mkt}, ... }

판정 규칙: 그 날 그리드에 **실린 것**(편입)을 센다 — accTdQty>0 필터를 걸지
않는다. 기존 로스터(1,009종목)와 같은 규칙이고, 게이트 관점에서도 이쪽이 맞다:
편입됐지만 아직 무체결인 종목(실측 298000, 185일 편입·전일 무체결)을 명단 밖으로
내면 "매매체결 대상이 아닙니다"라는 거짓 단정 + 오늘 봉 프로브 차단이 된다.
`days` 는 편입 일수다(기존 파일과 동일 산식: 실측 452430 days=276=편입 행수).
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timezone

DEFAULT_ARCHIVE = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "data", "nxt-archiver", "archive",
)
DEFAULT_ROSTER = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "data", "candle-store", "equity", "nxt", "_roster.json",
)

NOTE = (
    "넥스트레이드에서 **한 번이라도 체결이 집계된 종목**의 명단. 거래소 공개 일별 "
    "그리드 전 거래일(개장 2025-03-04~)을 훑어 만든다. LS 는 '현재 편입 종목'만 "
    "서빙하므로 편출 종목의 과거를 판정할 수 없다 — 그 공백을 이 파일이 메운다."
)
SOURCE = "https://www.nextrade.co.kr/brdinfoTime/brdinfoTimeList.do"


def short_code(isu_srd_cd: str) -> str:
    """단축코드 'A000660' → '000660'. 형식이 다르면 빈 문자열(그 행은 버린다)."""
    c = (isu_srd_cd or "").strip()
    if len(c) == 7 and c[0] == "A":
        return c[1:]
    return ""


def build(archive_root: str) -> dict:
    raw_dir = os.path.join(archive_root, "raw")
    days = sorted(
        f[3:11]
        for f in os.listdir(raw_dir)
        if f.startswith("bt_") and f.endswith(".json") and len(f) == 16
    )
    if not days:
        raise RuntimeError(f"{raw_dir} 에 bt_YYYYMMDD.json 이 없다 — 아카이브부터 돌릴 것")
    codes: dict[str, dict] = {}
    for day in days:
        path = os.path.join(raw_dir, f"bt_{day}.json")
        with open(path, encoding="utf-8") as f:
            payload = json.load(f)
        for row in payload.get("brdinfoTimeList") or []:
            code = short_code(str(row.get("isuSrdCd") or ""))
            if not code:
                continue
            entry = codes.setdefault(
                code, {"first": day, "last": day, "days": 0, "mkt": ""}
            )
            entry["days"] += 1
            if day < entry["first"]:
                entry["first"] = day
            if day > entry["last"]:
                entry["last"] = day
            mkt = str(row.get("mktNm") or "").strip()
            if mkt:
                entry["mkt"] = mkt
    covers_to = days[-1]
    return {
        "source": SOURCE,
        "note": NOTE,
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "covers_to": covers_to,
        "count": len(codes),
        # 마지막 커버 거래일에도 체결이 있던 종목 = 현재도 활발한 편입 종목.
        "current_count": sum(1 for v in codes.values() if v["last"] == covers_to),
        "codes": dict(sorted(codes.items())),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="NXT 로스터 빌더")
    ap.add_argument("--archive", default=DEFAULT_ARCHIVE, help="nxt-archive 루트")
    ap.add_argument("--roster", default=DEFAULT_ROSTER, help="출력 _roster.json 경로")
    a = ap.parse_args()

    roster = build(a.archive)
    os.makedirs(os.path.dirname(a.roster), exist_ok=True)
    tmp = a.roster + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(roster, f, ensure_ascii=False, indent=1)
    os.replace(tmp, a.roster)  # 원자 교체 — 엔진이 찢어진 파일을 읽는 일이 없다
    print(
        f"roster: {roster['count']}종목(현재 {roster['current_count']}), "
        f"covers_to={roster['covers_to']} → {a.roster}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
