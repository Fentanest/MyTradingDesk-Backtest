#!/usr/bin/env python3
"""캔들 스토어 타임스탬프를 진짜 UTC epoch 로 정규화한다.

저장된 `ts` 는 **KST 벽시계를 UTC epoch 로 인코딩**한 값이라 실제 절대 시각보다
정확히 9시간(32,400초) 앞서 있다. 예를 들어 실제 KST 09:01 인 봉이
`1752138060`(= UTC 09:01)로 적혀 있는데, 진짜 epoch 는 `1752105660` 이다.

국장 단일 시장에서는 생산자·소비자가 같은 규약을 쓰는 한 상대적으로 맞아서
드러나지 않았다. 그러나

  * `now()` 와 비교하는 순간 9시간 어긋나고,
  * 미장(ET + DST)을 넣으면 규약 자체가 성립하지 않으며,
  * 프런트 일부는 이미 `-9h` 를 보정하고 있어 **규약이 혼재**한다.

그래서 **분봉(`1m`) ts 에서만** 32,400 을 뺀다.

일봉 계열(`D`/`W`/`M`/`Y`)은 건드리지 않는다. 그 ts 는 절대 시각이 아니라
**날짜를 표현**하는 값이고, UTC 자정으로 두는 것이 관례이며 현재가 그 상태다.
KST 자정으로 바꾸면 `toISOString().slice(0, 10)` 로 날짜를 뽑는 차트에서
**하루씩 밀린다**(2026-05-04 → 2026-05-03).

안전장치:
  * 마커 파일로 **중복 실행을 막는다** — 두 번 돌리면 18시간이 밀린다.
  * 파일 단위 원자적 쓰기(tmp → rename). 중간에 죽어도 반쯤 쓰인 파일이 안 남는다.
  * `--dry-run` 이 기본. 실제 변환은 `--apply` 를 명시해야 한다.
"""
from __future__ import annotations

import argparse
import datetime as dt
import os
import sys
from pathlib import Path

KST_OFFSET_SECONDS = 9 * 3600
MARKER_NAME = ".ts-normalized-utc"

# 분봉만 대상. 일봉 계열은 날짜 표현이라 UTC 자정이 맞다(위 docstring 참고).
TARGET_TIMEFRAMES = ("1m",)


def normalize_file(path: Path, apply: bool) -> tuple[int, int]:
    """한 CSV 의 1열 ts 를 보정. (행 수, 변환 실패 행 수) 반환."""
    rows = 0
    bad = 0
    out_lines: list[str] = []
    with path.open("r", encoding="utf-8") as fh:
        for line in fh:
            stripped = line.rstrip("\n")
            if not stripped:
                continue
            head, sep, rest = stripped.partition(",")
            try:
                ts = int(head)
            except ValueError:
                # ts 가 아닌 줄(헤더 등)은 건드리지 않는다.
                bad += 1
                out_lines.append(stripped)
                continue
            rows += 1
            out_lines.append(f"{ts - KST_OFFSET_SECONDS}{sep}{rest}")

    if apply and rows:
        tmp = path.with_suffix(path.suffix + ".tmp")
        tmp.write_text("\n".join(out_lines) + "\n", encoding="utf-8")
        os.replace(tmp, path)  # 원자적 교체
    return rows, bad


def sample_preview(root: Path, limit: int = 3) -> None:
    """변환 전후를 눈으로 확인할 수 있게 샘플을 찍는다."""
    KST = dt.timezone(dt.timedelta(hours=9))
    shown = 0
    for venue in ("krx", "nxt"):
        for tf in TARGET_TIMEFRAMES:
            d = root / venue / tf
            if not d.is_dir():
                continue
            for csv in sorted(d.glob("*.csv"))[:1]:
                with csv.open() as fh:
                    first = fh.readline().split(",")[0]
                try:
                    ts = int(first)
                except ValueError:
                    continue
                before = dt.datetime.fromtimestamp(ts, KST)
                after = dt.datetime.fromtimestamp(ts - KST_OFFSET_SECONDS, KST)
                print(
                    f"  {venue}/{tf}/{csv.name:<12} "
                    f"KST 로 읽을 때  {before:%Y-%m-%d %H:%M}  ->  {after:%Y-%m-%d %H:%M}"
                )
                shown += 1
                if shown >= limit * 2:
                    return


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("root", type=Path, help="candle-store 디렉터리")
    ap.add_argument("--apply", action="store_true", help="실제로 변환한다(기본은 dry-run)")
    args = ap.parse_args()

    root: Path = args.root
    if not root.is_dir():
        print(f"경로 없음: {root}", file=sys.stderr)
        return 2

    marker = root / MARKER_NAME
    if marker.exists():
        print(f"이미 정규화됨 ({marker}). 두 번 돌리면 18시간이 밀린다 — 중단.", file=sys.stderr)
        return 3

    csvs = sorted(
        csv
        for tf in TARGET_TIMEFRAMES
        for csv in root.glob(f"*/{tf}/*.csv")
    )
    print(
        f"대상 파일 {len(csvs):,}개 (timeframe={'/'.join(TARGET_TIMEFRAMES)}) "
        f"· 보정 {-KST_OFFSET_SECONDS:+,}초"
    )
    print("일봉 계열(D/W/M/Y)은 날짜 표현이라 건드리지 않는다.")
    print("샘플 (KST 로 읽었을 때):")
    sample_preview(root)

    if not args.apply:
        print("\n[dry-run] 실제 변환하려면 --apply 를 붙인다.")
        return 0

    total_rows = 0
    for i, csv in enumerate(csvs, 1):
        rows, _bad = normalize_file(csv, apply=True)
        total_rows += rows
        if i % 5000 == 0:
            print(f"  ... {i:,}/{len(csvs):,} 파일 · {total_rows:,} 행", flush=True)

    marker.write_text(
        f"normalized_at={dt.datetime.now(dt.timezone.utc).isoformat()}\n"
        f"offset_seconds=-{KST_OFFSET_SECONDS}\n"
        f"files={len(csvs)}\nrows={total_rows}\n",
        encoding="utf-8",
    )
    print(f"완료: {len(csvs):,} 파일 · {total_rows:,} 행")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
