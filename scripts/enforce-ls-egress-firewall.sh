#!/usr/bin/env bash
# Candle LS REST/WS egress belongs only to this project coordinator.
# Other Compose bridges and host OUTPUT belong to their own policies.
# 정상 refresh는 기존 정책을 끊지 않고 set 네 개를 한 transaction으로 교체한다.
# table 부재·정책 drift 때만 static rules와 full set을 한 transaction으로 재구축한다.
# 컨테이너 재생성 중 identity가 잠시 비면 유계 재시도한다. 실행 중 coordinator의
# writable /app/data bind를 상태 경로 정본으로 삼아 볼륨 cutover 전후 경로가 엇갈리지
# 않게 한다. 끝까지 identity가 비어도 기존 ready state와 실제 kernel set이 함께 검증됐으면
# 둘 다 그대로 보존해 verified_at을 위조하지 않는다. stale/불일치 상태를 보존하는 안은
# fail-closed 신선도 계약 때문에 기각한다.
set -euo pipefail

PROJECT_ROOT="${LS_EGRESS_PROJECT_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
COMPOSE_PROJECT="mtd-backtest"
TABLE_NAME="mtd_backtest_ls_egress"
BRIDGE_NAME="mtd-bt-ls"
MODE="${1:---apply}"
STATE_MAX_AGE_SECONDS="${LS_EGRESS_FIREWALL_STATE_MAX_AGE_SECONDS:-180}"
STATE_FILE_UID="${LS_EGRESS_FIREWALL_STATE_UID:-0}"
STATE_FILE_GID="${LS_EGRESS_FIREWALL_STATE_GID:-1000}"
DNS_RETRY_ATTEMPTS="${LS_EGRESS_DNS_RETRY_ATTEMPTS:-3}"
DNS_RETRY_DELAY_SECONDS="${LS_EGRESS_DNS_RETRY_DELAY_SECONDS:-0.25}"
CONTAINER_RETRY_ATTEMPTS="${LS_EGRESS_CONTAINER_RETRY_ATTEMPTS:-6}"
CONTAINER_RETRY_DELAY_SECONDS="${LS_EGRESS_CONTAINER_RETRY_DELAY_SECONDS:-2}"

resolve_state_file() {
  local attempt container source
  local -a sources=()
  local container_seen=false
  if [ "${LS_EGRESS_FIREWALL_STATE_FILE+x}" = "x" ]; then
    [ -n "$LS_EGRESS_FIREWALL_STATE_FILE" ] || {
      echo "LS_EGRESS_FIREWALL_STATE_FILE must not be empty" >&2
      return 2
    }
    printf '%s\n' "$LS_EGRESS_FIREWALL_STATE_FILE"
    return 0
  fi
  for ((attempt = 1; attempt <= CONTAINER_RETRY_ATTEMPTS; attempt++)); do
    container="$(docker compose -p "$COMPOSE_PROJECT" ps -q ls-coordinator 2>/dev/null || true)"
    if [ -n "$container" ]; then
      container_seen=true
      mapfile -t sources < <(
        docker inspect --format \
          '{{range .Mounts}}{{if and (eq .Destination "/app/data") (eq .Type "bind") .RW}}{{println .Source}}{{end}}{{end}}' \
          "$container" 2>/dev/null | sed '/^[[:space:]]*$/d'
      )
      if [ "${#sources[@]}" -eq 1 ] && [[ "${sources[0]}" = /* ]] &&
        [ -d "${sources[0]}" ] && [ ! -L "${sources[0]}" ]; then
        source="${sources[0]}"
        printf '%s/repair-ledger/mtd-backtest-ls-egress-firewall.state.json\n' "${source%/}"
        return 0
      fi
    fi
    if [ "$attempt" -lt "$CONTAINER_RETRY_ATTEMPTS" ]; then
      echo "ls-coordinator data bind unavailable; retrying ($attempt/$CONTAINER_RETRY_ATTEMPTS)" >&2
      sleep "$CONTAINER_RETRY_DELAY_SECONDS"
    fi
  done
  if [ "$container_seen" = "true" ]; then
    echo "running ls-coordinator must expose exactly one writable regular bind at /app/data" >&2
    return 2
  fi
  printf '%s/data/operations/repair-ledger/mtd-backtest-ls-egress-firewall.state.json\n' "$PROJECT_ROOT"
}

cd "$PROJECT_ROOT"
[[ "$CONTAINER_RETRY_ATTEMPTS" =~ ^[0-9]+$ ]] && [ "$CONTAINER_RETRY_ATTEMPTS" -gt 0 ] || {
  echo "invalid LS egress firewall container retry configuration" >&2
  exit 2
}
STATE_FILE="$(resolve_state_file)" || exit $?
HARD_MAX_LS_DESTINATION_ADDRESSES=8
CONFIGURED_MAX_LS_DESTINATION_ADDRESSES="${LS_EGRESS_DNS_MAX_LS_ADDRESSES:-8}"
ENDPOINT_INVENTORY_FILE="${LS_EGRESS_ENDPOINT_INVENTORY_FILE:-$PROJECT_ROOT/ops/ls-egress-endpoints.json}"
UNKNOWN_ENDPOINTS_FILE="${LS_EGRESS_UNKNOWN_ENDPOINTS_FILE:-${STATE_FILE%/*}/mtd-backtest-ls-egress-unknown-endpoints.jsonl}"
OPERATION_LOCK_FILE="${LS_EGRESS_FIREWALL_LOCK_FILE:-${STATE_FILE}.lock}"
OPERATION_LOCK_WAIT_SECONDS="${LS_EGRESS_FIREWALL_LOCK_WAIT_SECONDS:-5}"
NFT_NETNS="${LS_EGRESS_NFT_NETNS:-}"

# `nft -j list table`에서 set elements·handle·counter를 제거하고 key를 정렬한 static policy의
# SHA-256. nft JSON schema가 바뀌면 새 출력을 눈으로 대조한 뒤 Go reader와 함께 갱신한다.
EXPECTED_POLICY_FINGERPRINT="f063adf857bbe57c56291ba9db1e759f85b12013a72d44af5b215c3c5ba5a438"
# 아래 POLICY_SOURCE 블록의 원문 SHA-256이다. rule을 고치고 커널 정규화 지문만
# 갱신하는 실수를 root 없는 정적 회귀와 실행 시 fail-closed 검사 양쪽에서 잡는다.
EXPECTED_POLICY_SOURCE_FINGERPRINT="e7ac5603e9843045cde2dd2f8ef2153b25314df520155744d8e200f8c264e671"
# 사람이 승인한 hostname/capability/caller/address inventory의 파일 SHA-256이다.
# DNS는 이 목록의 부분집합인지 감시할 뿐 kernel membership을 자동 확장하지 않는다.
EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT="69f2ab2c1f95b82db02454038e6f4cbe1425f21d511c01befed9eb79c5bf6e01"
ACTIVE_ENDPOINT_INVENTORY_FINGERPRINT="$EXPECTED_ENDPOINT_INVENTORY_FINGERPRINT"
if [ -n "${LS_EGRESS_TEST_ENDPOINT_INVENTORY_FINGERPRINT:-}" ]; then
  [ -n "$NFT_NETNS" ] || {
    echo "endpoint inventory fingerprint test override requires an isolated nft namespace" >&2
    exit 6
  }
  ACTIVE_ENDPOINT_INVENTORY_FINGERPRINT="$LS_EGRESS_TEST_ENDPOINT_INVENTORY_FINGERPRINT"
fi

declare -a TARGET_LS_ADDRESSES=()
declare -a TARGET_KIS_ADDRESSES=()
declare -a TARGET_REST_SOURCES=()
declare -a TARGET_WS_SOURCES=()
declare -a CURRENT_LS_DNS_ADDRESSES=()
declare -a MISSING_SOURCE_ROLES=()
failure_reason="unclassified_failure"

as_root() {
  if [ "$(id -u)" -eq 0 ]; then
    "$@"
  else
    sudo -n "$@"
  fi
}

nft_run() {
  if [ -n "$NFT_NETNS" ]; then
    as_root ip netns exec "$NFT_NETNS" nft "$@"
  else
    as_root nft "$@"
  fi
}

nft_table_present() {
  nft_run list table inet "$TABLE_NAME" >/dev/null 2>&1
}

is_ipv4() {
  local address="$1" octet
  local -a octets=()
  IFS=. read -r -a octets <<<"$address"
  [ "${#octets[@]}" -eq 4 ] || return 1
  for octet in "${octets[@]}"; do
    [[ "$octet" =~ ^[0-9]{1,3}$ ]] || return 1
    [ "$octet" -le 255 ] || return 1
  done
}

sort_unique_array() {
  local name="$1"
  local -n values="$name"
  local -a sorted=()
  if [ "${#values[@]}" -gt 0 ]; then
    mapfile -t sorted < <(printf '%s\n' "${values[@]}" | LC_ALL=C sort -u)
  fi
  values=("${sorted[@]}")
}

array_csv() {
  local name="$1" value
  local -n values="$name"
  value=""
  if [ "${#values[@]}" -gt 0 ]; then
    value="$(IFS=,; printf '%s' "${values[*]}")"
  fi
  printf '%s' "$value"
}

array_nft_elements() {
  local name="$1" value
  local -n values="$name"
  value=""
  if [ "${#values[@]}" -gt 0 ]; then
    value="$(IFS=', '; printf '%s' "${values[*]}")"
  fi
  printf '%s' "$value"
}

array_json() {
  if [ "$#" -eq 0 ]; then
    printf '[]'
    return
  fi
  printf '%s\0' "$@" | jq -Rs 'split("\u0000")[:-1]'
}

arrays_overlap() {
  local left_name="$1" right_name="$2" left right
  local -n left_values="$left_name"
  local -n right_values="$right_name"
  for left in "${left_values[@]}"; do
    for right in "${right_values[@]}"; do
      [ "$left" != "$right" ] || return 0
    done
  done
  return 1
}

unix_now() {
  if [ -n "${LS_EGRESS_TEST_NOW_UNIX:-}" ]; then
    printf '%s\n' "$LS_EGRESS_TEST_NOW_UNIX"
  else
    date +%s
  fi
}

write_state() {
  local status="$1" reason="$2"
  local directory temporary boot_id now verified_at rest_source
  local ls_json kis_json rest_json ws_json current_dns_json missing_roles_json
  directory="$(dirname "$STATE_FILE")"
  mkdir -p "$directory"
  boot_id="$(tr -d '[:space:]' </proc/sys/kernel/random/boot_id)"
  now="$(unix_now)"
  verified_at=0
  [ "$status" != "ready" ] || verified_at="$now"
  rest_source="${TARGET_REST_SOURCES[0]:-}"
  ls_json="$(array_json "${TARGET_LS_ADDRESSES[@]}")"
  kis_json="$(array_json "${TARGET_KIS_ADDRESSES[@]}")"
  rest_json="$(array_json "${TARGET_REST_SOURCES[@]}")"
  ws_json="$(array_json "${TARGET_WS_SOURCES[@]}")"
  current_dns_json="$(array_json "${CURRENT_LS_DNS_ADDRESSES[@]}")"
  missing_roles_json="$(array_json "${MISSING_SOURCE_ROLES[@]}")"
  temporary="$(mktemp "$directory/.ls-egress-firewall-state.XXXXXX")"
  jq -cn \
    --arg status "$status" \
    --arg reason "$reason" \
    --arg boot_id "$boot_id" \
    --arg rest_source "$rest_source" \
    --arg policy_fingerprint "$EXPECTED_POLICY_FINGERPRINT" \
    --arg endpoint_inventory_fingerprint "$ACTIVE_ENDPOINT_INVENTORY_FINGERPRINT" \
    --argjson updated_at_unix "$now" \
    --argjson verified_at_unix "$verified_at" \
    --argjson ls_addresses "$ls_json" \
    --argjson kis_addresses "$kis_json" \
    --argjson rest_sources "$rest_json" \
    --argjson ws_sources "$ws_json" \
    --argjson current_ls_dns_addresses "$current_dns_json" \
    --argjson missing_source_roles "$missing_roles_json" \
    '{schema_version:1,status:$status,updated_at_unix:$updated_at_unix,
      verified_at_unix:$verified_at_unix,boot_id:$boot_id,
      address_count:($ls_addresses|length),rest_source:$rest_source,reason:$reason,
      policy_fingerprint:$policy_fingerprint,ls_addresses:$ls_addresses,
      endpoint_inventory_fingerprint:$endpoint_inventory_fingerprint,
      current_ls_dns_addresses:$current_ls_dns_addresses,
      dns_observed_at_unix:$updated_at_unix,
      missing_source_roles:$missing_source_roles,
      kis_addresses:$kis_addresses,rest_sources:$rest_sources,ws_sources:$ws_sources}' \
    >"$temporary"
  chgrp "$STATE_FILE_GID" "$temporary"
  chmod 0640 "$temporary"
  sync -f "$temporary"
  mv -f "$temporary" "$STATE_FILE"
  sync -f "$directory"
}

normalized_static_policy() {
  nft_run -j list table inet "$TABLE_NAME" | jq -Sc '
    [.nftables[] |
      if .table then {table:(.table|del(.handle))}
      elif .set then {set:(.set|del(.handle,.elem))}
      elif .chain then {chain:(.chain|del(.handle))}
      elif .rule then {rule:(.rule|del(.handle)|.expr |= map(select(has("counter")|not)))}
      else empty end] |
    [.[] | select(.table)] + [.[] | select(.set)] +
    [.[] | select(.chain)] + [.[] | select(.rule)]
  '
}

current_policy_fingerprint() {
  nft_table_present || return 1
  normalized_static_policy | sha256sum | awk '{print $1}'
}

policy_is_current() {
  local fingerprint
  fingerprint="$(current_policy_fingerprint 2>/dev/null)" || return 1
  [ "$fingerprint" = "$EXPECTED_POLICY_FINGERPRINT" ]
}

policy_source_fingerprint() {
  awk '
    /^  # MTD_POLICY_SOURCE_BEGIN$/ { capture=1; next }
    /^  # MTD_POLICY_SOURCE_END$/ { capture=0 }
    capture { print }
  ' "${BASH_SOURCE[0]}" | sha256sum | awk '{print $1}'
}

verify_policy_source_contract() {
  local actual
  actual="$(policy_source_fingerprint)"
  [ "$actual" = "$EXPECTED_POLICY_SOURCE_FINGERPRINT" ] || {
    echo "LS egress policy source fingerprint mismatch; review rules and refresh both fingerprints" >&2
    return 1
  }
}

state_file_metadata_is_valid() {
  local metadata
  [ -f "$STATE_FILE" ] && [ ! -L "$STATE_FILE" ] || return 1
  metadata="$(stat -c '%u %g %a' "$STATE_FILE")" || return 1
  [ "$metadata" = "$STATE_FILE_UID $STATE_FILE_GID 640" ]
}

read_set_addresses() {
  local set_name="$1" output_name="$2" payload address
  local -n output="$output_name"
  output=()
  payload="$(nft_run -j list set inet "$TABLE_NAME" "$set_name")" || return 1
  mapfile -t output < <(jq -r '.nftables[] | select(.set? != null) | .set.elem[]?' <<<"$payload" | LC_ALL=C sort -u)
  for address in "${output[@]}"; do
    is_ipv4 "$address" || return 1
  done
}

inventory_fingerprint() {
  sha256sum "$ENDPOINT_INVENTORY_FILE" | awk '{print $1}'
}

load_approved_endpoint_inventory() {
  local actual address inventory_max
  [ -f "$ENDPOINT_INVENTORY_FILE" ] && [ ! -L "$ENDPOINT_INVENTORY_FILE" ] || {
    echo "LS endpoint inventory must be a regular non-symlink file" >&2
    return 1
  }
  actual="$(inventory_fingerprint)" || return 1
  [ "$actual" = "$ACTIVE_ENDPOINT_INVENTORY_FINGERPRINT" ] || {
    echo "LS endpoint inventory fingerprint mismatch" >&2
    return 1
  }
  jq -e --argjson hard_max "$HARD_MAX_LS_DESTINATION_ADDRESSES" '
    . as $inventory |
    .schema_version == 1 and .hostname == "openapi.ls-sec.co.kr" and
    (.maximum_destination_addresses | type == "number" and . == floor and . > 0 and . <= $hard_max) and
    (.destinations | type == "array" and length > 0 and length <= $inventory.maximum_destination_addresses) and
    (([.destinations[].address] | length) == ([.destinations[].address] | unique | length)) and
    all(.destinations[];
      (.address | type == "string") and
      ((.capabilities | sort) == ["rest:8080", "ws:9443"]) and
      (.approval_evidence | type == "string" and length > 0)) and
    .callers["rest:8080"] == ["ls-coordinator"] and
    .callers["ws:9443"] == ["ls-coordinator"]
  ' "$ENDPOINT_INVENTORY_FILE" >/dev/null || {
    echo "LS endpoint inventory schema/capability/caller contract is invalid" >&2
    return 1
  }
  inventory_max="$(jq -r '.maximum_destination_addresses' "$ENDPOINT_INVENTORY_FILE")"
  [ "$inventory_max" -le "$CONFIGURED_MAX_LS_DESTINATION_ADDRESSES" ] || {
    echo "configured LS destination cap is narrower than the approved inventory" >&2
    return 1
  }
  mapfile -t TARGET_LS_ADDRESSES < <(jq -r '.destinations[].address' "$ENDPOINT_INVENTORY_FILE" | LC_ALL=C sort -u)
  [ "${#TARGET_LS_ADDRESSES[@]}" -le "$HARD_MAX_LS_DESTINATION_ADDRESSES" ] || return 1
  for address in "${TARGET_LS_ADDRESSES[@]}"; do
    is_ipv4 "$address" || return 1
  done
}

append_unknown_endpoint() {
  local address="$1" directory temporary now
  directory="$(dirname "$UNKNOWN_ENDPOINTS_FILE")"
  mkdir -p "$directory"
  now="$(unix_now)"
  temporary="$(mktemp "$directory/.ls-egress-unknown.XXXXXX")"
  if [ -f "$UNKNOWN_ENDPOINTS_FILE" ]; then
    cp "$UNKNOWN_ENDPOINTS_FILE" "$temporary"
  fi
  jq -cn --arg address "$address" --arg hostname "openapi.ls-sec.co.kr" --arg reason "unapproved_ls_endpoint" --argjson observed_at_unix "$now" \
    '{schema_version:1,observed_at_unix:$observed_at_unix,hostname:$hostname,address:$address,reason:$reason}' >>"$temporary"
  chgrp "$STATE_FILE_GID" "$temporary"
  chmod 0640 "$temporary"
  mv -f "$temporary" "$UNKNOWN_ENDPOINTS_FILE"
}

verify_current_ls_dns_is_approved() {
  local address candidate approved
  CURRENT_LS_DNS_ADDRESSES=()
  resolve_ipv4_addresses openapi.ls-sec.co.kr CURRENT_LS_DNS_ADDRESSES || {
    failure_reason="dns_resolution_failed"
    return 3
  }
  sort_unique_array CURRENT_LS_DNS_ADDRESSES
  [ "${#CURRENT_LS_DNS_ADDRESSES[@]}" -gt 0 ] &&
    [ "${#CURRENT_LS_DNS_ADDRESSES[@]}" -le "$HARD_MAX_LS_DESTINATION_ADDRESSES" ] || {
      failure_reason="ls_dns_address_cap_exceeded"
      return 6
    }
  for address in "${CURRENT_LS_DNS_ADDRESSES[@]}"; do
    approved=false
    for candidate in "${TARGET_LS_ADDRESSES[@]}"; do
      if [ "$candidate" = "$address" ]; then approved=true; break; fi
    done
    if [ "$approved" != "true" ]; then
      append_unknown_endpoint "$address"
      echo "current LS DNS returned an unapproved endpoint: $address" >&2
      failure_reason="unapproved_ls_endpoint"
      return 8
    fi
  done
  return 0
}

prepare_approved_ls_inventory() {
  failure_reason="endpoint_inventory_invalid"
  load_approved_endpoint_inventory || return 6
  failure_reason="dns_resolution_failed"
  verify_current_ls_dns_is_approved || return $?
  return 0
}

render_full_policy() {
  local ls_elements kis_elements rest_elements ws_elements
  if nft_table_present; then
    printf 'delete table inet %s\n' "$TABLE_NAME"
  fi
  # MTD_POLICY_SOURCE_BEGIN
  cat <<EOF
add table inet $TABLE_NAME
add set inet $TABLE_NAME ls_ipv4 { type ipv4_addr; flags interval; }
add set inet $TABLE_NAME kis_ipv4 { type ipv4_addr; flags interval; }
add set inet $TABLE_NAME rest_sources { type ipv4_addr; }
add set inet $TABLE_NAME ws_sources { type ipv4_addr; }
add chain inet $TABLE_NAME forward { type filter hook forward priority -1; policy accept; }
add rule inet $TABLE_NAME forward iifname != "$BRIDGE_NAME" counter return comment "MTD backtest preserve other project bridges"
add rule inet $TABLE_NAME forward ip daddr { 10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16 } counter return comment "MTD preserve forwarded local IPv4"
add rule inet $TABLE_NAME forward ip6 daddr { ::1/128, fc00::/7, fe80::/10 } counter return comment "MTD preserve forwarded local IPv6"
add rule inet $TABLE_NAME forward ip daddr @ls_ipv4 tcp dport 8080 ip saddr @rest_sources counter accept comment "MTD LS REST egress authorized source and destination"
add rule inet $TABLE_NAME forward tcp dport 8080 limit rate 10/second burst 20 packets log prefix "MTD_LS_REJECT REST " comment "MTD LS REST deny log"
add rule inet $TABLE_NAME forward tcp dport 8080 counter reject comment "MTD LS REST deny new destination"
add rule inet $TABLE_NAME forward ip daddr @kis_ipv4 tcp dport 9443 counter accept comment "MTD preserve independent KIS REST 9443"
add rule inet $TABLE_NAME forward ip daddr @ls_ipv4 tcp dport 9443 ip saddr @ws_sources counter accept comment "MTD LS WS egress authorized source and destination"
add rule inet $TABLE_NAME forward tcp dport 9443 limit rate 10/second burst 20 packets log prefix "MTD_LS_REJECT WS " comment "MTD LS WS deny log"
add rule inet $TABLE_NAME forward tcp dport 9443 counter reject comment "MTD LS WS deny new destination"

EOF
  # MTD_POLICY_SOURCE_END
  ls_elements="$(array_nft_elements TARGET_LS_ADDRESSES)"
  kis_elements="$(array_nft_elements TARGET_KIS_ADDRESSES)"
  rest_elements="$(array_nft_elements TARGET_REST_SOURCES)"
  ws_elements="$(array_nft_elements TARGET_WS_SOURCES)"
  [ -z "$ls_elements" ] || printf 'add element inet %s ls_ipv4 { %s }\n' "$TABLE_NAME" "$ls_elements"
  [ -z "$kis_elements" ] || printf 'add element inet %s kis_ipv4 { %s }\n' "$TABLE_NAME" "$kis_elements"
  [ -z "$rest_elements" ] || printf 'add element inet %s rest_sources { %s }\n' "$TABLE_NAME" "$rest_elements"
  [ -z "$ws_elements" ] || printf 'add element inet %s ws_sources { %s }\n' "$TABLE_NAME" "$ws_elements"
}

with_policy_file() {
  local action="$1" directory policy_file status
  directory="$(dirname "$STATE_FILE")"
  mkdir -p "$directory"
  policy_file="$(mktemp "$directory/.ls-egress-policy.XXXXXX.nft")"
  render_full_policy >"$policy_file"
  status=0
  if [ "$action" = "check" ]; then
    nft_run --check -f "$policy_file" || status=$?
  else
    nft_run -f "$policy_file" || status=$?
  fi
  rm -f "$policy_file"
  return "$status"
}

apply_exact_sets() {
  local ls_elements kis_elements rest_elements ws_elements
  local ls_add="" kis_add="" rest_add="" ws_add=""
  ls_elements="$(array_nft_elements TARGET_LS_ADDRESSES)"
  kis_elements="$(array_nft_elements TARGET_KIS_ADDRESSES)"
  rest_elements="$(array_nft_elements TARGET_REST_SOURCES)"
  ws_elements="$(array_nft_elements TARGET_WS_SOURCES)"
  [ -z "$ls_elements" ] || ls_add="add element inet $TABLE_NAME ls_ipv4 { $ls_elements }"
  [ -z "$kis_elements" ] || kis_add="add element inet $TABLE_NAME kis_ipv4 { $kis_elements }"
  [ -z "$rest_elements" ] || rest_add="add element inet $TABLE_NAME rest_sources { $rest_elements }"
  [ -z "$ws_elements" ] || ws_add="add element inet $TABLE_NAME ws_sources { $ws_elements }"
  nft_run -f - <<EOF
flush set inet $TABLE_NAME ls_ipv4
flush set inet $TABLE_NAME kis_ipv4
flush set inet $TABLE_NAME rest_sources
flush set inet $TABLE_NAME ws_sources
$ls_add
$kis_add
$rest_add
$ws_add
EOF
}

install_empty_deny_first() {
  TARGET_LS_ADDRESSES=()
  TARGET_KIS_ADDRESSES=()
  TARGET_REST_SOURCES=()
  TARGET_WS_SOURCES=()
  with_policy_file apply
}

resolve_ipv4_addresses() {
  local hostname="$1" output_name="$2" attempt address
  local -n output="$output_name"
  output=()
  for ((attempt = 1; attempt <= DNS_RETRY_ATTEMPTS; attempt++)); do
    mapfile -t output < <(getent ahostsv4 "$hostname" | awk '{print $1}' | LC_ALL=C sort -u)
    if [ "${#output[@]}" -gt 0 ]; then
      for address in "${output[@]}"; do
        is_ipv4 "$address" || return 1
      done
      return 0
    fi
    if [ "$attempt" -lt "$DNS_RETRY_ATTEMPTS" ]; then
      sleep "$DNS_RETRY_DELAY_SECONDS"
    fi
  done
  return 1
}

container_ip() {
  local service="$1" container address ipv6
  container="$(docker compose -p "$COMPOSE_PROJECT" ps -q "$service")"
  [ -n "$container" ] || { echo "container missing: $service" >&2; return 1; }
  address="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$container")"
  ipv6="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.GlobalIPv6Address}}{{end}}' "$container")"
  [ -z "$ipv6" ] || [ "$ipv6" = "invalid IP" ] || {
    echo "IPv6 container egress is enabled but this policy is IPv4-only: $service" >&2
    return 1
  }
  is_ipv4 "$address" || { echo "invalid container IPv4 for $service" >&2; return 1; }
  printf '%s' "$address"
}

verify_applied_policy() {
  local actual_fingerprint actual_ls actual_kis actual_rest actual_ws
  actual_fingerprint="$(current_policy_fingerprint)" || {
    echo "LS egress table missing during postcondition verification" >&2
    return 1
  }
  [ "$actual_fingerprint" = "$EXPECTED_POLICY_FINGERPRINT" ] || {
    echo "LS egress static policy fingerprint mismatch: actual=$actual_fingerprint expected=$EXPECTED_POLICY_FINGERPRINT" >&2
    return 1
  }
  actual_ls="$(read_set_addresses ls_ipv4 ACTUAL_LS_ADDRESSES && array_csv ACTUAL_LS_ADDRESSES)" || return 1
  actual_kis="$(read_set_addresses kis_ipv4 ACTUAL_KIS_ADDRESSES && array_csv ACTUAL_KIS_ADDRESSES)" || return 1
  actual_rest="$(read_set_addresses rest_sources ACTUAL_REST_SOURCES && array_csv ACTUAL_REST_SOURCES)" || return 1
  actual_ws="$(read_set_addresses ws_sources ACTUAL_WS_SOURCES && array_csv ACTUAL_WS_SOURCES)" || return 1
  [ "$actual_ls" = "$(array_csv TARGET_LS_ADDRESSES)" ] || { echo "LS destination set mismatch" >&2; return 1; }
  [ "$actual_kis" = "$(array_csv TARGET_KIS_ADDRESSES)" ] || { echo "KIS destination set mismatch" >&2; return 1; }
  [ "$actual_rest" = "$(array_csv TARGET_REST_SOURCES)" ] || { echo "LS REST source set mismatch" >&2; return 1; }
  [ "$actual_ws" = "$(array_csv TARGET_WS_SOURCES)" ] || { echo "LS WS source set mismatch" >&2; return 1; }
}

load_ready_state() {
  local current_boot updated now age
  now="$(unix_now)"
  state_file_metadata_is_valid || { echo "LS egress state metadata is not root:GID 0640 regular-file" >&2; return 1; }
  jq -e \
    --arg fingerprint "$EXPECTED_POLICY_FINGERPRINT" \
    --arg inventory_fingerprint "$ACTIVE_ENDPOINT_INVENTORY_FINGERPRINT" \
    --argjson now "$now" \
    --argjson maximum "$HARD_MAX_LS_DESTINATION_ADDRESSES" '
    .ls_addresses as $ls_addresses |
    .updated_at_unix as $updated |
    .schema_version == 1 and .status == "ready" and
    .policy_fingerprint == $fingerprint and
    .endpoint_inventory_fingerprint == $inventory_fingerprint and
    ($ls_addresses | type == "array" and length > 0 and length <= $maximum and . == (sort | unique)) and
    (.current_ls_dns_addresses | type == "array" and length > 0 and . == (sort | unique)) and
    ((.current_ls_dns_addresses - $ls_addresses) | length == 0) and
    .dns_observed_at_unix == .updated_at_unix and
    (.missing_source_roles | type == "array" and length == 0) and
    (.kis_addresses | type == "array" and . == (sort | unique)) and
    (.rest_sources | type == "array" and length == 1 and . == (sort | unique)) and
    (.ws_sources | type == "array" and length == 1 and . == (sort | unique)) and
    .address_count == (.ls_addresses | length) and
    .rest_source == .rest_sources[0] and
    .ws_sources == .rest_sources and
    .verified_at_unix == .updated_at_unix
  ' "$STATE_FILE" >/dev/null || { echo "LS egress extended state is invalid" >&2; return 1; }
  mapfile -t TARGET_LS_ADDRESSES < <(jq -r '.ls_addresses[]' "$STATE_FILE")
  mapfile -t TARGET_KIS_ADDRESSES < <(jq -r '.kis_addresses[]' "$STATE_FILE")
  mapfile -t TARGET_REST_SOURCES < <(jq -r '.rest_sources[]' "$STATE_FILE")
  mapfile -t TARGET_WS_SOURCES < <(jq -r '.ws_sources[]' "$STATE_FILE")
  mapfile -t CURRENT_LS_DNS_ADDRESSES < <(jq -r '.current_ls_dns_addresses[]' "$STATE_FILE")
  current_boot="$(tr -d '[:space:]' </proc/sys/kernel/random/boot_id)"
  [ "$(jq -r '.boot_id' "$STATE_FILE")" = "$current_boot" ] || { echo "LS egress state is from another boot" >&2; return 1; }
  updated="$(jq -r '.updated_at_unix' "$STATE_FILE")"
  age="$((now - updated))"
  [ "$updated" -gt 0 ] && [ "$age" -ge 0 ] && [ "$age" -le "$STATE_MAX_AGE_SECONDS" ] || {
    echo "LS egress state is stale" >&2
    return 1
  }
}

verify_current_container_identities() {
  local coordinator_ip
  coordinator_ip="$(container_ip ls-coordinator)" || return 1
  [ "$coordinator_ip" = "$(array_csv TARGET_REST_SOURCES)" ] &&
    [ "$coordinator_ip" = "$(array_csv TARGET_WS_SOURCES)" ] || {
    echo "LS egress state belongs to another coordinator container" >&2
    return 1
  }
}

resolve_container_identities_once() {
  local coordinator_ip
  MISSING_SOURCE_ROLES=()
  if ! coordinator_ip="$(container_ip ls-coordinator)"; then
    MISSING_SOURCE_ROLES+=("ls-coordinator:rest" "ls-coordinator:ws")
    return 1
  fi
  TARGET_REST_SOURCES=("$coordinator_ip")
  TARGET_WS_SOURCES=("$coordinator_ip")
}

resolve_container_identities_with_retry() {
  local attempt
  for ((attempt = 1; attempt <= CONTAINER_RETRY_ATTEMPTS; attempt++)); do
    if resolve_container_identities_once; then
      return 0
    fi
    if [ "$attempt" -lt "$CONTAINER_RETRY_ATTEMPTS" ]; then
      echo "container identity incomplete; retrying ($attempt/$CONTAINER_RETRY_ATTEMPTS)" >&2
      sleep "$CONTAINER_RETRY_DELAY_SECONDS"
    fi
  done
  return 1
}

prepare_target_policy() {
  local existing_policy_valid="$1"
  local -a previous_kis=()
  if [ "$existing_policy_valid" = "true" ]; then
    read_set_addresses kis_ipv4 previous_kis || previous_kis=()
  fi

  prepare_approved_ls_inventory || return $?

  failure_reason="container_identity_failed"
  resolve_container_identities_with_retry || return 4

  if ! resolve_ipv4_addresses openapi.koreainvestment.com TARGET_KIS_ADDRESSES; then
    TARGET_KIS_ADDRESSES=()
    if [ "$existing_policy_valid" = "true" ] && [ "${#previous_kis[@]}" -gt 0 ]; then
      TARGET_KIS_ADDRESSES=("${previous_kis[@]}")
      echo "KIS DNS resolution failed; preserving the last verified non-overlapping KIS set" >&2
    else
      echo "KIS DNS resolution failed; no verified KIS set is available" >&2
    fi
  fi
  sort_unique_array TARGET_LS_ADDRESSES
  sort_unique_array TARGET_KIS_ADDRESSES
  if arrays_overlap TARGET_LS_ADDRESSES TARGET_KIS_ADDRESSES; then
    failure_reason="broker_dns_overlap"
    return 5
  fi
}

record_failure_and_exit() {
  local status="$1" existing_policy_valid="$2" existing_verified_allowlist="$3"
  if [ "$failure_reason" = "container_identity_failed" ] && [ "$existing_verified_allowlist" = "true" ]; then
    echo "container identity unavailable after bounded retries; preserving verified allowlist and original freshness stamp" >&2
    return "$status"
  elif [ "$failure_reason" = "broker_dns_overlap" ] && [ "$existing_policy_valid" = "true" ]; then
    TARGET_KIS_ADDRESSES=()
    if ! apply_exact_sets; then
      install_empty_deny_first || true
    fi
  elif [ "$existing_policy_valid" != "true" ]; then
    install_empty_deny_first || true
  fi
  write_state blocked "$failure_reason"
  return "$status"
}

validate_configuration() {
  local value
  for value in \
    "$STATE_MAX_AGE_SECONDS" "$STATE_FILE_UID" "$STATE_FILE_GID" \
    "$DNS_RETRY_ATTEMPTS" "$CONTAINER_RETRY_ATTEMPTS" "$CONFIGURED_MAX_LS_DESTINATION_ADDRESSES" \
    "$OPERATION_LOCK_WAIT_SECONDS"
  do
    [[ "$value" =~ ^[0-9]+$ ]] || return 1
  done
  [ "$STATE_MAX_AGE_SECONDS" -gt 0 ] &&
    [ "$DNS_RETRY_ATTEMPTS" -gt 0 ] &&
    [ "$CONTAINER_RETRY_ATTEMPTS" -gt 0 ] &&
    [ "$CONFIGURED_MAX_LS_DESTINATION_ADDRESSES" -gt 0 ] &&
    [ "$CONFIGURED_MAX_LS_DESTINATION_ADDRESSES" -le "$HARD_MAX_LS_DESTINATION_ADDRESSES" ] &&
    [ "$OPERATION_LOCK_WAIT_SECONDS" -gt 0 ]
}

acquire_operation_lock() {
  mkdir -p "$(dirname "$OPERATION_LOCK_FILE")"
  exec 8>"$OPERATION_LOCK_FILE"
  flock -w "$OPERATION_LOCK_WAIT_SECONDS" 8
}

if [ "$MODE" != "--bootstrap" ] && [ "$MODE" != "--apply" ] && [ "$MODE" != "--dry-run" ] && [ "$MODE" != "--check" ] && [ "$MODE" != "--rollback" ]; then
  echo "usage: $0 [--bootstrap|--dry-run|--apply|--check|--rollback]" >&2
  echo "note: --check is enforcing; a failed check writes blocked state until a successful refresh" >&2
  exit 2
fi

cd "$PROJECT_ROOT"
validate_configuration || { echo "invalid LS egress firewall numeric configuration" >&2; exit 2; }
acquire_operation_lock || { echo "could not acquire LS egress firewall operation lock" >&2; exit 7; }
if [ "${LS_EGRESS_TEST_HOLD_LOCK_SECONDS:-0}" != "0" ]; then
  [ -n "$NFT_NETNS" ] || { echo "lock hold test hook requires an isolated nft namespace" >&2; exit 6; }
  sleep "$LS_EGRESS_TEST_HOLD_LOCK_SECONDS"
fi

if [ "$MODE" = "--rollback" ]; then
  if nft_table_present; then
    nft_run delete table inet "$TABLE_NAME"
  fi
  write_state blocked policy_rolled_back
  echo "LS egress nft policy removed"
  exit 0
fi

if ! verify_policy_source_contract; then
  write_state blocked policy_source_fingerprint_mismatch
  exit 1
fi
if [ "$MODE" = "--bootstrap" ]; then
  failure_reason="deny_first_bootstrap_failed"
  trap 'status=$?; if [ "$status" -ne 0 ]; then write_state blocked "$failure_reason" || true; fi; exit "$status"' EXIT
  if ! policy_is_current; then
    install_empty_deny_first
  fi
  write_state blocked deny_first_waiting_for_container_identity
  trap - EXIT
  echo "LS egress deny-first present with application egress blocked until verified refresh"
  exit 0
fi

if [ "$MODE" = "--check" ]; then
  echo "LS egress enforcing check: failure writes blocked state until a successful refresh" >&2
  failure_reason="postcondition_check_failed"
  trap 'status=$?; if [ "$status" -ne 0 ]; then write_state blocked "$failure_reason" || true; fi; exit "$status"' EXIT
  load_ready_state
  verify_current_container_identities
  verify_applied_policy
  verify_current_ls_dns_is_approved
  trap - EXIT
  echo "LS egress nft policy, exact sets, current identities, and extended state verified"
  exit 0
fi

existing_policy_valid=false
existing_verified_allowlist=false
if policy_is_current; then
  existing_policy_valid=true
  # 보존 자격은 static fingerprint만으로 주지 않는다. fresh ready state가 가리키는
  # exact set과 kernel readback까지 일치해야 한다. 검사 뒤 prepare가 새 target을
  # 구성하므로 이 판정은 반드시 먼저 수행한다.
  if load_ready_state >/dev/null 2>&1 && verify_applied_policy >/dev/null 2>&1; then
    existing_verified_allowlist=true
  fi
fi

prepare_status=0
prepare_target_policy "$existing_policy_valid" || prepare_status=$?
if [ "$prepare_status" -ne 0 ]; then
  record_failure_and_exit "$prepare_status" "$existing_policy_valid" "$existing_verified_allowlist"
  exit "$prepare_status"
fi

if [ "$MODE" = "--dry-run" ]; then
  with_policy_file check
  echo "LS egress dry-run OK: full policy syntax, LS-DNS=${#TARGET_LS_ADDRESSES[@]}, KIS-DNS=${#TARGET_KIS_ADDRESSES[@]}, coordinator=1, WS-callers=1"
  exit 0
fi

failure_reason="nft_apply_failed"
trap 'status=$?; if [ "$status" -ne 0 ]; then write_state blocked "$failure_reason" || true; fi; exit "$status"' EXIT

if [ "$existing_policy_valid" = "true" ]; then
  if [ "${LS_EGRESS_TEST_DELETE_TABLE_BEFORE_UPDATE:-0}" = "1" ]; then
    [ -n "$NFT_NETNS" ] || { echo "TOCTOU test hook requires an isolated nft namespace" >&2; exit 6; }
    nft_run delete table inet "$TABLE_NAME"
  fi
  if ! apply_exact_sets; then
    failure_reason="nft_update_failed_rebuilding"
    write_state blocked "$failure_reason"
    with_policy_file apply
  fi
else
  failure_reason="policy_rebuild_failed"
  write_state blocked policy_rebuild_required
  with_policy_file apply
fi

if [ "${LS_EGRESS_TEST_TAMPER_AFTER_APPLY:-0}" = "1" ]; then
  [ -n "$NFT_NETNS" ] || { echo "postcondition test hook requires an isolated nft namespace" >&2; exit 6; }
  nft_run add element inet "$TABLE_NAME" rest_sources '{ 10.231.1.99 }'
fi

failure_reason="postcondition_verification_failed"
verify_applied_policy
write_state ready policy_applied_and_verified
trap - EXIT
echo "LS egress nft policy applied and verified without an empty-set refresh interval"
