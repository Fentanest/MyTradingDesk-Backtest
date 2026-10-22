#!/usr/bin/env bash
# 미장 백필 자동 이어달리기 — cron 이 주기적으로 부른다.
#
# 중단·재기동 뒤 durable checkpoint를 이어 주는 호환 runner다. 호출 수 기본
# 상한은 없고 유한 work queue/source bottom이 종료 조건이다.
#
# 이미 돌고 있으면 엔진이 `already_running` 을 돌려주므로 중복 실행이 안 된다.
# 전부 완료되면 더 시작하지 않는다.
# 자동 이어달리기는 LS 복구 계약과 같은 04:00~09:00 KST 안에서만 허용한다.
# 호스트/cron TZ는 판정에 쓰지 않고 Asia/Seoul을 명시한다.
set -uo pipefail
ENGINE="${ENGINE:-http://127.0.0.1:${CORE_ENGINE_PORT:-3098}}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOG="${LOG:-$ROOT/data/diagnostics/candle-store/logs/us-backfill-keepalive.log}"
CURL_BIN="${CURL_BIN:-curl}"
MINUTE_DAYS="${MINUTE_DAYS:-94}"

now_kst() {
  if [ "${KEEPALIVE_TEST_MODE:-0}" = "1" ] && [ -n "${KEEPALIVE_TEST_NOW_KST:-}" ]; then
    printf '%s\n' "$KEEPALIVE_TEST_NOW_KST"
  else
    TZ=Asia/Seoul date '+%Y-%m-%d %H:%M:%S'
  fi
}

stamp() { now_kst; }
now="$(now_kst)"
hour="${now#* }"
hour="${hour%%:*}"
case "$hour" in
  04|05|06|07|08) ;;
  *)
    echo "$now KST 실행 차단 — 자동 백필 허용 창은 04:00~09:00" >> "$LOG"
    exit 0
    ;;
esac

st=$("$CURL_BIN" -s --max-time 10 "$ENGINE/api/us-candles/backfill/status" 2>/dev/null) || {
  echo "$(stamp) 엔진 응답 없음 — 건너뜀" >> "$LOG"; exit 0; }

read -r running mode done total deepen_supported periods <<<"$(printf '%s' "$st" | python3 -c '
import sys,json
d=json.load(sys.stdin)
print(d.get("running"), d.get("mode", ""), d.get("done",0), d.get("total",0),
      d.get("deepen_past_edate_supported"), ",".join(d.get("periods") or []))
' 2>/dev/null)" || exit 0

[ "$running" = "True" ] && exit 0

# P5가 true인 뒤의 정본은 D/W/M/Y 백필 재시작이 아니라 별도 점진 딥닝
# 스케줄러다. 딥닝이 끝나면 같은 상태 파일의 mode/done이 deepen 런 의미로
# 바뀌므로, 아래 구 백필 완료 산술로 흘리면 20분마다 20,000콜 백필을 잘못
# 재요청한다. mode=deepen은 스케줄러가 다음 밤 이어받게 두고 여기서는 끝낸다.
if [ "$deepen_supported" = "True" ] && [ "$mode" = "deepen" ]; then
  exit 0
fi

# LS g3203이 과거 edate를 존중하지 않는다고 2종목에서 확정되면 점진 딥닝은
# 사용할 수 없다. 그때만 94일 1m 백필을 별도 작은 예산으로 이어 달린다.
# 마지막 1m 런이 전부 완료됐으면 다시 시작하지 않는다. P5가 null/true인 동안은
# 이 분기에 들어가지 않아 probe나 정상 딥닝과 경합하지 않는다.
if [ "$deepen_supported" = "False" ]; then
  if [ "$mode" = "backfill" ] && [ "$periods" = "1m" ] && \
     [ "$total" != "0" ] && [ "$done" = "$total" ]; then
    exit 0
  fi
  r=$("$CURL_BIN" -s --max-time 20 -X POST \
        "$ENGINE/api/us-candles/backfill/start?periods=1m&minute_days=$MINUTE_DAYS" \
        2>/dev/null)
  echo "$(stamp) 1m 시드 이어달리기 ($done/$total, ${MINUTE_DAYS}일) -> $(printf '%s' "$r" | head -c 120)" >> "$LOG"
  exit 0
fi

[ "$total" != "0" ] && [ "$done" = "$total" ] && exit 0

r=$("$CURL_BIN" -s --max-time 20 -X POST \
      "$ENGINE/api/us-candles/backfill/start?periods=D,W,M,Y" 2>/dev/null)
echo "$(stamp) 이어달리기 ($done/$total) -> $(printf '%s' "$r" | head -c 120)" >> "$LOG"
