#!/usr/bin/env bash
# 미장 캔들 백필 상태 보기.
#
#   ./scripts/us-backfill-status.sh       한 번 보고 끝
#   ./scripts/us-backfill-status.sh -w    30초마다 갱신 (Ctrl+C 로 종료)
#
# 백필은 core-engine 컨테이너 안에서 돈다. 이 터미널·세션과 무관하게 계속되고,
# 컨테이너가 재시작해도 체크포인트에서 자동 재개된다.
# 이 스크립트는 읽기만 하므로 언제 몇 번을 돌려도 안전하다.
set -uo pipefail
ENGINE="${ENGINE:-http://127.0.0.1:${CORE_ENGINE_PORT:-3098}}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${ROOT:-$(cd "$HERE/.." && pwd)}"
export ENGINE

show() {
  echo "════════ 미장 백필 상태 · $(date '+%Y-%m-%d %H:%M:%S') ════════"
  if ! docker compose -f "$ROOT/docker-compose.yml" ps --format '{{.Service}} {{.Status}}' 2>/dev/null | grep -q 'core-engine.*healthy'; then
    echo "  ⚠ core-engine 이 정상이 아니다. 되살리는 법:"
    printf '      cd %q && docker compose up -d core-engine\n' "$ROOT"
    echo "    뜨면 체크포인트에서 자동 재개된다 — 시작 명령을 다시 넣을 필요 없다."
    return
  fi
  curl -s --max-time 10 "$ENGINE/api/us-candles/backfill/status" | python3 "$HERE/_us_backfill_render.py"
  echo
  echo "  적재 현황"
  for p in D W M Y 1m; do
    dir="$ROOT/data/candle-store/equity/us/$p"
    [ -d "$dir" ] || continue
    n=$(find "$dir" -name '*.csv' 2>/dev/null | wc -l)
    printf "    %-3s %6s 종목\n" "$p" "$n"
  done
  sz=$(du -sh "$ROOT/data/candle-store/equity/us" 2>/dev/null | cut -f1)
  [ -n "${sz:-}" ] && echo "    총 용량 $sz"
  echo
}

if [ "${1:-}" = "-w" ]; then
  while true; do clear; show; echo "  (30초마다 갱신 · Ctrl+C 로 종료)"; sleep 30; done
else
  show
fi
