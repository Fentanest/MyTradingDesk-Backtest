#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
SCRIPT="${SCRIPT_DIR}/../us-backfill-keepalive.sh"
FIXTURE="$(mktemp -d)"
trap 'rm -rf "$FIXTURE"' EXIT
FAKE_CURL="$FIXTURE/curl"
CALLS="$FIXTURE/calls"
LOG="$FIXTURE/keepalive.log"

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'printf "%s\n" "$*" >> "$FAKE_CURL_CALLS"' \
  'printf "%s\n" "$FAKE_CURL_STATUS"' > "$FAKE_CURL"
chmod +x "$FAKE_CURL"

# 주간에는 상태 GET조차 만들지 않고 자동 호출 주체를 fail-closed한다. 호스트 TZ와
# 무관하게 명시 KST 테스트 시각으로 판정한다.
FAKE_CURL_CALLS="$CALLS" \
FAKE_CURL_STATUS='{"running":false,"mode":"backfill","done":0,"total":48912,"deepen_past_edate_supported":false,"periods":["1m"]}' \
KEEPALIVE_TEST_MODE=1 KEEPALIVE_TEST_NOW_KST="2026-08-26 12:00:00" TZ=UTC \
CURL_BIN="$FAKE_CURL" LOG="$LOG" "$SCRIPT"
[ ! -e "$CALLS" ] || [ ! -s "$CALLS" ]
grep -q '실행 차단.*04:00~09:00' "$LOG"

# 확대된 마지막 1시간은 08:59까지 허용하고 09:00부터 다시 차단한다.
: > "$CALLS"
FAKE_CURL_CALLS="$CALLS" \
FAKE_CURL_STATUS='{"running":false,"mode":"deepen","done":25,"total":48912,"deepen_past_edate_supported":true,"periods":["D","W","M","Y"]}' \
KEEPALIVE_TEST_MODE=1 KEEPALIVE_TEST_NOW_KST="2026-08-26 08:59:59" TZ=UTC \
CURL_BIN="$FAKE_CURL" LOG="$LOG" "$SCRIPT"
[ "$(wc -l < "$CALLS" | tr -d ' ')" = "1" ]
: > "$CALLS"
KEEPALIVE_TEST_MODE=1 KEEPALIVE_TEST_NOW_KST="2026-08-26 09:00:00" TZ=UTC \
CURL_BIN="$FAKE_CURL" LOG="$LOG" "$SCRIPT"
[ ! -s "$CALLS" ]

# 점진 딥닝 완료 뒤 mode/done은 구 D/W/M/Y 완료 카운터가 아니다. GET 한 번만 하고
# 20,000콜 백필 POST를 만들지 않아야 한다.
FAKE_CURL_CALLS="$CALLS" \
FAKE_CURL_STATUS='{"running":false,"mode":"deepen","done":25,"total":48912,"deepen_past_edate_supported":true,"periods":["D","W","M","Y"]}' \
KEEPALIVE_TEST_MODE=1 KEEPALIVE_TEST_NOW_KST="2026-08-26 04:00:00" TZ=Pacific/Kiritimati \
CURL_BIN="$FAKE_CURL" LOG="$LOG" "$SCRIPT"
[ "$(wc -l < "$CALLS" | tr -d ' ')" = "1" ]
! grep -q -- '-X POST' "$CALLS"

echo 'us-backfill-keepalive: deepen 모드 재백필 차단 회귀 통과'
