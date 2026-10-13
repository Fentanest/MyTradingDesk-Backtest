#!/usr/bin/env bash
# U3 국장 복구 승계기(v2).
#
# schema v1 `nightly-candle-budget.json`의 500+100/600은 당시 충돌 회피 상한을
# 증명하는 불변 감사자료다. 이 스크립트는 그 파일을 생성·갱신하지 않는다. 실제 LS
# 전송은 provider-wide coordinator가 TR별 공식 유량과 lane으로 조정하고, 이 런은
# durable F4/W2 checkpoint에서 이어 간다. 종료는 유한 작업목록과 durable cursor가
# 정하며, 반복 cursor·무진전·throttle 회로는 중앙 egress가 맡는다.
set -uo pipefail

REPOSITORY_ROOT="${REPAIR_REPOSITORY_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
DATA_ROOT="${REPAIR_DATA_ROOT:-$REPOSITORY_ROOT/data}"
ENV_FILE="${REPAIR_ENV_FILE:-$REPOSITORY_ROOT/.env}"
PYTHON_BIN="${REPAIR_PYTHON_BIN:-python3}"
F4_SCRIPT="${REPAIR_F4_SCRIPT:-$REPOSITORY_ROOT/scripts/repair-f4-nxt-minute-gaps.py}"
W2_SCRIPT="${REPAIR_W2_SCRIPT:-$REPOSITORY_ROOT/scripts/repair-w2-minute-gaps.py}"
FIREWALL_SCRIPT="${REPAIR_FIREWALL_SCRIPT:-$REPOSITORY_ROOT/scripts/enforce-ls-egress-firewall.sh}"
LEDGER_DIR="$DATA_ROOT/operations/repair-ledger"
F4_STATE="$LEDGER_DIR/f4-repair-state.json"
W2_STATE="$LEDGER_DIR/w2-repair-state.json"
V1_AUDIT="$LEDGER_DIR/nightly-candle-budget.json"
CHECKPOINT="$LEDGER_DIR/ls-repair-checkpoint.json"
LOCK_FILE="$LEDGER_DIR/ls-repair-checkpoint.lock"
LOG_FILE="${REPAIR_LOG_FILE:-$DATA_ROOT/diagnostics/candle-repair/logs/nightly-candle-repairs.log}"
FIREWALL_STATE="${REPAIR_FIREWALL_STATE_FILE:-$LEDGER_DIR/mtd-backtest-ls-egress-firewall.state.json}"
FIREWALL_STATE_UID="${REPAIR_FIREWALL_STATE_UID:-0}"
FIREWALL_STATE_GID="${REPAIR_FIREWALL_STATE_GID:-1000}"
COORDINATOR_READY_PROBE="${REPAIR_COORDINATOR_READY_PROBE:-curl}"
COORDINATOR_READY_URL="${REPAIR_COORDINATOR_READY_URL:-http://127.0.0.1:3096/health/ready}"
EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT="69f2ab2c1f95b82db02454038e6f4cbe1425f21d511c01befed9eb79c5bf6e01"
MODE="dry-run"

if [ "${1:-}" = "--execute" ]; then
  MODE="execute"
elif [ -n "${1:-}" ]; then
  echo "사용법: $0 [--execute]" >&2
  exit 2
fi

now_kst() {
  if [ "${REPAIR_TEST_MODE:-0}" = "1" ] && [ -n "${REPAIR_TEST_NOW_KST:-}" ]; then
    printf '%s\n' "$REPAIR_TEST_NOW_KST"
  else
    TZ=Asia/Seoul date '+%Y-%m-%d %H:%M:%S'
  fi
}

log() {
  local line
  line="$(now_kst) $*"
  printf '%s\n' "$line"
  if [ "$MODE" = "execute" ]; then
    printf '%s\n' "$line" >> "$LOG_FILE"
  fi
}

fail_closed() {
  log "실행 차단: $*"
  exit 6
}

validate_ls_egress_preflight() {
  local metadata firewall_output ready_output
  [ -f "$FIREWALL_STATE" ] && [ ! -L "$FIREWALL_STATE" ] || {
    log "LS egress preflight: 방화벽 state가 regular non-symlink 파일이 아님"
    return 1
  }
  metadata="$(stat -c '%u %g %a' "$FIREWALL_STATE")" || return 1
  [ "$metadata" = "$FIREWALL_STATE_UID $FIREWALL_STATE_GID 640" ] || {
    log "LS egress preflight: 방화벽 state 소유권·mode 불일치($metadata)"
    return 1
  }
  jq -e --arg fingerprint "$EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT" '
    .schema_version == 1 and .status == "ready" and
    .endpoint_inventory_fingerprint == $fingerprint
  ' "$FIREWALL_STATE" >/dev/null || {
    log "LS egress preflight: 승인 endpoint inventory 지문이 없거나 다름"
    return 1
  }
  if ! firewall_output="$("$FIREWALL_SCRIPT" --check 2>&1)"; then
    log "LS egress preflight: enforcing check 실패 — $firewall_output"
    return 1
  fi
  if ! ready_output="$("$COORDINATOR_READY_PROBE" -fsS --connect-timeout 2 --max-time 3 "$COORDINATOR_READY_URL" 2>&1)"; then
    log "LS egress preflight: coordinator ready 실패 — $ready_output"
    return 1
  fi
}

json_number() {
  local path="$1" filter="$2"
  [ -f "$path" ] || { printf '0\n'; return; }
  jq -er "($filter // 0) as \$value
    | if ((\$value | type) == \"number\" and \$value >= 0 and \$value == (\$value | floor))
      then \$value else error(\"non-negative integer required\") end" "$path"
}

required_json_number() {
  local path="$1" filter="$2"
  [ -f "$path" ] || return 1
  jq -er "($filter) as \$value
    | if ((\$value | type) == \"number\" and \$value >= 0 and \$value == (\$value | floor))
      then \$value else error(\"required non-negative integer missing\") end" "$path"
}

f4_seen() {
  [ -f "$F4_STATE" ] || { printf '0\n'; return; }
  jq -r '
    (.results // {}) as $results
    | if has("examined") then
        [.examined[]? | select(($results[.] // {}).status != "error")] | length
      else
        [$results | to_entries[] | select(.value.status == "fixed" or .value.status == "skipped")] | length
      end
  ' "$F4_STATE"
}

w2_resolved() {
  [ -f "$W2_STATE" ] || { printf '0\n'; return; }
  jq -er '
    (.tasks | map(.key)) as $tasks
    | ([.completed[]?, .preserved[]?] | unique) as $keys
    | if all($keys[]; . as $key | $tasks | index($key) != null)
      then $keys | length else error("unknown W2 resolved key") end
  ' "$W2_STATE"
}

w2_source_unavailable() {
  [ -f "$W2_STATE" ] || { printf '0\n'; return; }
  jq -er '
    (.tasks | map(.key)) as $tasks
    | ([.source_unavailable[]?] | unique) as $keys
    | if all($keys[]; . as $key | $tasks | index($key) != null)
      then $keys | length else error("unknown W2 source_unavailable key") end
  ' "$W2_STATE"
}

w2_data_invalid() {
  [ -f "$W2_STATE" ] || { printf '0\n'; return; }
  jq -er '
    (.tasks | map(.key)) as $tasks
    | ([.store_data_invalid[]?, .provider_payload_invalid[]?] | unique) as $keys
    | if all($keys[]; . as $key | $tasks | index($key) != null)
      then $keys | length else error("unknown W2 data-invalid key") end
  ' "$W2_STATE"
}

w2_pending() {
  [ -f "$W2_STATE" ] || { printf '0\n'; return; }
  jq -er '
    (.tasks | map(.key)) as $tasks
    | ([.completed[]?, .preserved[]?, .source_unavailable[]?,
        .store_data_invalid[]?, .provider_payload_invalid[]?] | unique) as $settled
    | if all($settled[]; . as $key | $tasks | index($key) != null)
      then ($tasks | length) - ($settled | length) else error("unknown W2 settled key") end
  ' "$W2_STATE"
}

positive_delta() {
  if [ "$1" -gt "$2" ]; then printf '%s\n' "$(($1 - $2))"; else printf '0\n'; fi
}

atomic_from_stdin() {
  local destination="$1" temporary
  temporary="$(mktemp "$LEDGER_DIR/.${destination##*/}.XXXXXX")" || return 1
  chmod 0644 "$temporary" || { rm -f "$temporary"; return 1; }
  tee "$temporary" >/dev/null || { rm -f "$temporary"; return 1; }
  sync -f "$temporary" && mv -f "$temporary" "$destination" && sync -f "$LEDGER_DIR"
}

current_summary() {
  local f4_targets f4_seen_count w2_tasks w2_completed w2_resolved_count w2_unavailable w2_invalid
  f4_targets="$(json_number "$F4_STATE" '.targets | length')" || return 1
  f4_seen_count="$(f4_seen)" || return 1
  w2_tasks="$(json_number "$W2_STATE" '.tasks | length')" || return 1
  w2_completed="$(json_number "$W2_STATE" '.completed | length')" || return 1
  w2_resolved_count="$(w2_resolved)" || return 1
  w2_unavailable="$(w2_source_unavailable)" || return 1
  w2_invalid="$(w2_data_invalid)" || return 1
  printf 'F4 판별=%s/%s(잔여 %s), W2 fixed=%s resolved=%s/%s(unresolved %s, source_unavailable %s, data_invalid %s)' \
    "$f4_seen_count" "$f4_targets" "$((f4_targets - f4_seen_count))" \
    "$w2_completed" "$w2_resolved_count" "$w2_tasks" "$((w2_tasks - w2_resolved_count))" \
    "$w2_unavailable" "$w2_invalid"
}

validate_checkpoint() {
  [ ! -f "$CHECKPOINT" ] || jq -e '
    type == "object" and .schema_version == 2
    and (.run_id | type == "string")
    and (.status | type == "string")
    and ((.f4_calls_start | type) == "number" and .f4_calls_start >= 0)
    and ((.w2_calls_start | type) == "number" and .w2_calls_start >= 0)
    and (if .status == "idle" then
      ((.f4_calls_end | type) == "number" and .f4_calls_end >= .f4_calls_start)
      and ((.w2_calls_end | type) == "number" and .w2_calls_end >= .w2_calls_start)
      and ((.f4_seen_end | type) == "number" and .f4_seen_end >= 0)
      and ((.w2_completed_end | type) == "number" and .w2_completed_end >= 0)
      and ((.w2_resolved_end // .w2_completed_end | type) == "number")
    else true end)
  ' "$CHECKPOINT" >/dev/null
}

validate_cross_run_continuity() {
  [ -f "$CHECKPOINT" ] || return 0
  [ "$(jq -r '.status' "$CHECKPOINT")" = "idle" ] || \
    fail_closed "이전 v2 런이 idle로 종결되지 않음"

  local previous_f4_calls previous_w2_calls previous_f4_seen previous_w2_completed previous_w2_resolved
  local current_f4_calls current_w2_calls current_f4_seen current_w2_completed current_w2_resolved
  previous_f4_calls="$(required_json_number "$CHECKPOINT" '.f4_calls_end')" || return 1
  previous_w2_calls="$(required_json_number "$CHECKPOINT" '.w2_calls_end')" || return 1
  previous_f4_seen="$(required_json_number "$CHECKPOINT" '.f4_seen_end')" || return 1
  previous_w2_completed="$(required_json_number "$CHECKPOINT" '.w2_completed_end')" || return 1
  previous_w2_resolved="$(required_json_number "$CHECKPOINT" '(.w2_resolved_end // .w2_completed_end)')" || return 1
  current_f4_calls="$(required_json_number "$F4_STATE" '.calls_total')" || return 1
  current_w2_calls="$(required_json_number "$W2_STATE" '.calls_total')" || return 1
  current_f4_seen="$(f4_seen)" || return 1
  current_w2_completed="$(required_json_number "$W2_STATE" '.completed | length')" || return 1
  current_w2_resolved="$(w2_resolved)" || return 1

  [ "$current_f4_calls" -ge "$previous_f4_calls" ] || return 1
  [ "$current_w2_calls" -ge "$previous_w2_calls" ] || return 1
  [ "$current_f4_seen" -ge "$previous_f4_seen" ] || return 1
  [ "$current_w2_completed" -ge "$previous_w2_completed" ] || return 1
  [ "$current_w2_resolved" -ge "$previous_w2_resolved" ] || return 1
}

warn_legacy_quota_knobs() {
  [ -f "$ENV_FILE" ] || return 0
  local key
  for key in \
    REPAIR_TOTAL_BUDGET REPAIR_DEEPEN_BUDGET \
    US_CANDLE_UPDATE_MAX_CALLS US_CANDLE_DEEPEN_MAX_CALLS
  do
    if grep -Eq "^[[:space:]]*${key}=" "$ENV_FILE"; then
      log "호환 경고: ${key}는 v1 quota 키라 무시됨; 중앙 egress 흐름 제어로 이전됨"
    fi
  done
}

warn_legacy_quota_knobs

if [ "$MODE" = "dry-run" ]; then
  summary="$(current_summary)" || fail_closed "F4/W2 상태 JSON이 손상됨 — 네트워크·쓰기 0건"
  validate_checkpoint || fail_closed "v2 checkpoint가 손상됨 — 네트워크·쓰기 0건"
  log "DRY-RUN: ${summary}; provider-wide 중앙 발신 흐름 제어; 네트워크·쓰기 0건"
  exit 0
fi

now="$(now_kst)"
run_hour="${now#* }"; run_hour="${run_hour%%:*}"
if [ "$run_hour" -lt 4 ] || [ "$run_hour" -ge 9 ]; then
  log "실행 차단: 현재 ${now#* } KST, 복구 background lane 허용 창은 04:00~09:00"
  exit 2
fi

if [ "${REPAIR_TEST_MODE:-0}" != "1" ] && [ "$(id -u)" -ne 0 ]; then
  exec sudo -n -- "$0" --execute
fi

mkdir -p "$LEDGER_DIR" || fail_closed "원장 디렉터리를 만들 수 없음: $LEDGER_DIR"
touch "$LOG_FILE" || fail_closed "실행 로그를 쓸 수 없음: $LOG_FILE"
exec 9>"$LOCK_FILE" || fail_closed "실행 락 파일을 열 수 없음: $LOCK_FILE"
if ! flock -n 9; then
  log "실행 건너뜀: 같은 U3 복구 런이 이미 실행 중"
  exit 0
fi

validate_ls_egress_preflight || \
  fail_closed "LS 유계 DNS 방화벽·coordinator ready 선행조건 불충족 — checkpoint/worker/호출 0건"

# v1은 존재하면 schema만 확인하고 hash를 고정한다. 절대로 jq write하지 않는다.
v1_hash="absent"
if [ -f "$V1_AUDIT" ]; then
  jq -e 'type == "object" and .schema_version == 1' "$V1_AUDIT" >/dev/null || \
    fail_closed "v1 감사 원장이 손상됨 — 수정하지 않고 중단"
  v1_hash="$(sha256sum "$V1_AUDIT" | awk '{print $1}')"
fi

validate_checkpoint || fail_closed "v2 checkpoint가 손상됨"
validate_cross_run_continuity || \
  fail_closed "F4/W2 상태가 이전 종결 checkpoint보다 뒤로 감김 — 네트워크·쓰기 0건"
f4_start="$(required_json_number "$F4_STATE" '.calls_total')" || fail_closed "F4 calls_total 손상"
w2_start="$(required_json_number "$W2_STATE" '.calls_total')" || fail_closed "W2 calls_total 손상"
previous_run_id="$(jq -r '.run_id // ""' "$CHECKPOINT" 2>/dev/null || true)"
run_id="$(date -u '+%Y%m%dT%H%M%SZ')-$$"
jq -n \
  --arg run_id "$run_id" --arg previous_run_id "$previous_run_id" \
  --arg started_at "$now" --arg v1_hash "$v1_hash" \
  --argjson f4 "$f4_start" --argjson w2 "$w2_start" \
  '{schema_version:2,run_id:$run_id,status:"running",started_at:$started_at,updated_at:$started_at,
    previous_run_id:(if $previous_run_id == "" then null else $previous_run_id end),
    v1_audit_sha256:$v1_hash,f4_calls_start:$f4,w2_calls_start:$w2,
    calls_this_run:0,stopped_because:null}' \
  | atomic_from_stdin "$CHECKPOINT" || fail_closed "v2 checkpoint 원자 생성 실패"

summary="$(current_summary)" || fail_closed "F4/W2 상태 JSON 손상"
log "U3 v2 시작: ${summary}; 일 quota·기본 call-count 상한 없음"

f4_targets="$(required_json_number "$F4_STATE" '.targets | length')" || fail_closed "F4 targets 손상"
f4_seen_count="$(f4_seen)" || fail_closed "F4 cursor 손상"
used=0
worker_rc=0
if [ "$f4_seen_count" -lt "$f4_targets" ]; then
  f4_output="$($PYTHON_BIN "$F4_SCRIPT" --execute --data-root "$DATA_ROOT" \
    --env-file "$ENV_FILE" --state "$F4_STATE" 2>&1)"
  f4_rc=$?
  log "$f4_output"
  if [ "$f4_rc" -ne 0 ] && [ "$f4_rc" -ne 3 ] && [ "$f4_rc" -ne 4 ]; then
    log "F4 비정상 종료(rc=$f4_rc) — W2는 호출하지 않음"
    worker_rc="$f4_rc"
  fi
fi

f4_calls="$(required_json_number "$F4_STATE" '.calls_total')" || fail_closed "F4 실행 후 counter 손상"
w2_calls="$(required_json_number "$W2_STATE" '.calls_total')" || fail_closed "W2 counter 손상"
used="$(( $(positive_delta "$f4_calls" "$f4_start") + $(positive_delta "$w2_calls" "$w2_start") ))"

w2_tasks="$(required_json_number "$W2_STATE" '.tasks | length')" || fail_closed "W2 tasks 손상"
w2_pending_count="$(w2_pending)" || fail_closed "W2 pending cursor 손상"
if [ "$worker_rc" -eq 0 ] && [ "$w2_pending_count" -gt 0 ]; then
  w2_output="$($PYTHON_BIN "$W2_SCRIPT" --execute --data-root "$DATA_ROOT" \
    --env-file "$ENV_FILE" --state "$W2_STATE" 2>&1)"
  w2_rc=$?
  log "$w2_output"
  if [ "$w2_rc" -ne 0 ] && [ "$w2_rc" -ne 3 ]; then
    log "W2 비정상 종료(rc=$w2_rc)"
    worker_rc="$w2_rc"
  fi
fi

f4_calls="$(required_json_number "$F4_STATE" '.calls_total')" || fail_closed "종료 F4 counter 손상"
w2_calls="$(required_json_number "$W2_STATE" '.calls_total')" || fail_closed "종료 W2 counter 손상"
used="$(( $(positive_delta "$f4_calls" "$f4_start") + $(positive_delta "$w2_calls" "$w2_start") ))"
summary="$(current_summary)" || fail_closed "종료 요약 손상"
f4_seen_end="$(f4_seen)" || fail_closed "종료 F4 cursor 손상"
w2_completed_end="$(required_json_number "$W2_STATE" '.completed | length')" || \
  fail_closed "종료 W2 cursor 손상"
w2_resolved_end="$(w2_resolved)" || fail_closed "종료 W2 resolved cursor 손상"
w2_source_unavailable_end="$(w2_source_unavailable)" || \
  fail_closed "종료 W2 source_unavailable cursor 손상"
w2_data_invalid_end="$(w2_data_invalid)" || \
  fail_closed "종료 W2 data-invalid cursor 손상"
finished_at="$(now_kst)"
if [ "$worker_rc" -ne 0 ]; then
  stopped="worker_error"
elif [ "$w2_data_invalid_end" -gt 0 ]; then
  stopped="data_invalid"
else
  stopped="checkpoint"
fi

jq --arg updated_at "$finished_at" --arg summary "$summary" --arg stopped "$stopped" \
  --argjson calls "$used" --argjson f4_end "$f4_calls" --argjson w2_end "$w2_calls" \
  --argjson f4_seen "$f4_seen_end" --argjson w2_completed "$w2_completed_end" \
  --argjson w2_resolved "$w2_resolved_end" \
  --argjson w2_source_unavailable "$w2_source_unavailable_end" \
  --argjson w2_data_invalid "$w2_data_invalid_end" \
  --argjson worker_rc "$worker_rc" \
  '.status="idle" | .updated_at=$updated_at | .calls_this_run=$calls
   | .stopped_because=$stopped | .summary=$summary
   | .f4_calls_end=$f4_end | .w2_calls_end=$w2_end
   | .f4_seen_end=$f4_seen | .w2_completed_end=$w2_completed
   | .w2_resolved_end=$w2_resolved | .w2_source_unavailable_end=$w2_source_unavailable
   | .w2_data_invalid_end=$w2_data_invalid
   | if $worker_rc == 0 then del(.worker_exit_code) else .worker_exit_code=$worker_rc end' "$CHECKPOINT" \
  | atomic_from_stdin "$CHECKPOINT" || fail_closed "v2 종료 checkpoint 갱신 실패"

if [ -f "$V1_AUDIT" ] && [ "$(sha256sum "$V1_AUDIT" | awk '{print $1}')" != "$v1_hash" ]; then
  fail_closed "v1 감사 원장이 실행 중 변경됨"
fi
log "U3 v2 종료: 이번 런 ${used}콜, stopped_because=${stopped}; ${summary}"
if [ "$worker_rc" -ne 0 ]; then
  exit "$worker_rc"
fi
