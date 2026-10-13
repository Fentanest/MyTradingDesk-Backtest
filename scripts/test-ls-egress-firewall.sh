#!/usr/bin/env bash
# Real nft tests run only in throwaway network namespaces. No broker/DNS request is emitted.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SUFFIX="$$"
FIREWALL_NS="mtd-ls-fw-$SUFFIX"
CLIENT_NS="mtd-ls-client-$SUFFIX"
SERVER_NS="mtd-ls-server-$SUFFIX"
TEST_ROOT="$(mktemp -d)"
MOCK_BIN="$TEST_ROOT/bin"
STATE_FILE="$TEST_ROOT/mtd-backtest-ls-egress-firewall.state.json"
UNKNOWN_ENDPOINTS_FILE="$TEST_ROOT/ls-egress-unknown-endpoints.jsonl"
INVENTORY_FILE="$TEST_ROOT/ls-egress-endpoints.json"
FIREWALL="$PROJECT_ROOT/scripts/enforce-ls-egress-firewall.sh"

cleanup() {
  local namespace pid
  for namespace in "$SERVER_NS" "$CLIENT_NS" "$FIREWALL_NS"; do
    while read -r pid; do
      [ -z "$pid" ] || sudo -n kill "$pid" >/dev/null 2>&1 || true
    done < <(sudo -n ip netns pids "$namespace" 2>/dev/null || true)
    sudo -n ip netns del "$namespace" >/dev/null 2>&1 || true
  done
  find "$TEST_ROOT" -depth -delete >/dev/null 2>&1 || true
}
trap cleanup EXIT

for command in ip nft curl python3; do
  command -v "$command" >/dev/null || { echo "missing test command: $command" >&2; exit 2; }
done
sudo -n true

mkdir -p "$MOCK_BIN"
cat >"$MOCK_BIN/getent" <<'EOF'
#!/usr/bin/env bash
if [ "${MOCK_DNS_MODE:-ok}" = "fail" ]; then
  exit 2
fi
case "${2:-}" in
  openapi.ls-sec.co.kr)
    for address in ${MOCK_LS_IPS:-${MOCK_LS_IP:-198.51.100.2}}; do
      printf '%s STREAM openapi.ls-sec.co.kr\n' "$address"
    done
    ;;
  openapi.koreainvestment.com)
    [ "${MOCK_KIS_DNS_MODE:-ok}" != "fail" ] || exit 2
    printf '%s STREAM openapi.koreainvestment.com\n' "${MOCK_KIS_IP:-198.51.100.4}"
    ;;
  *) exit 3 ;;
esac
EOF
cat >"$MOCK_BIN/docker" <<'EOF'
#!/usr/bin/env bash
if [ "${MOCK_CONTAINER_MODE:-ok}" = "fail" ]; then
  exit 3
fi
if [ "${1:-}" = "compose" ] && [ "${2:-}" = "-p" ] && [ "${3:-}" = "mtd-backtest" ]; then
  set -- compose "${@:4}"
fi
if [ "${1:-}" = "compose" ] && [ "${2:-}" = "ps" ] && [ "${3:-}" = "-q" ]; then
  if [ "${MOCK_CONTAINER_FAILURE_CALLS:-0}" -gt 0 ]; then
    count=0
    [ ! -f "${MOCK_CONTAINER_COUNTER_FILE:?}" ] || count="$(cat "$MOCK_CONTAINER_COUNTER_FILE")"
    if [ "$count" -lt "$MOCK_CONTAINER_FAILURE_CALLS" ]; then
      printf '%s\n' "$((count + 1))" >"$MOCK_CONTAINER_COUNTER_FILE"
      exit 3
    fi
  fi
  printf 'container-%s\n' "${4:-missing}"
  exit 0
fi
if [ "${1:-}" = "inspect" ] && { [ "${2:-}" = "-f" ] || [ "${2:-}" = "--format" ]; }; then
  if [[ "${3:-}" == *'.Mounts'* ]]; then
    printf '%s\n' "${MOCK_COORDINATOR_DATA_SOURCE:?}"
    exit 0
  fi
  if [[ "${3:-}" == *GlobalIPv6Address* ]]; then
    printf '\n'
    exit 0
  fi
  case "${4:-}" in
    container-ls-coordinator) printf '10.231.1.2\n' ;;
    *) exit 4 ;;
  esac
  exit 0
fi
exit 5
EOF
chmod 0755 "$MOCK_BIN/getent" "$MOCK_BIN/docker"

cat >"$INVENTORY_FILE" <<'EOF'
{
  "schema_version": 1,
  "hostname": "openapi.ls-sec.co.kr",
  "maximum_destination_addresses": 8,
  "destinations": [
    {
      "address": "198.51.100.2",
      "capabilities": ["rest:8080", "ws:9443"],
      "approval_evidence": "isolated-fixture-a"
    },
    {
      "address": "198.51.100.3",
      "capabilities": ["rest:8080", "ws:9443"],
      "approval_evidence": "isolated-fixture-b"
    }
  ],
  "callers": {
    "rest:8080": ["ls-coordinator"],
    "ws:9443": ["ls-coordinator"]
  }
}
EOF
INVENTORY_FINGERPRINT="$(sha256sum "$INVENTORY_FILE" | awk '{print $1}')"

sudo -n ip netns add "$FIREWALL_NS"
sudo -n ip netns add "$CLIENT_NS"
sudo -n ip netns add "$SERVER_NS"
sudo -n ip link add "bt-ls-$SUFFIX" type veth peer name eth0 netns "$CLIENT_NS"
sudo -n ip link set "bt-ls-$SUFFIX" netns "$FIREWALL_NS"
sudo -n ip -n "$FIREWALL_NS" link set "bt-ls-$SUFFIX" name "mtd-bt-ls"
sudo -n ip link add "wan-mtd-$SUFFIX" type veth peer name eth0 netns "$SERVER_NS"
sudo -n ip link set "wan-mtd-$SUFFIX" netns "$FIREWALL_NS"

sudo -n ip -n "$FIREWALL_NS" link set lo up
sudo -n ip -n "$FIREWALL_NS" address add 10.231.1.1/24 dev "mtd-bt-ls"
sudo -n ip -n "$FIREWALL_NS" link set "mtd-bt-ls" up
sudo -n ip -n "$FIREWALL_NS" address add 198.51.100.1/24 dev "wan-mtd-$SUFFIX"
sudo -n ip -n "$FIREWALL_NS" link set "wan-mtd-$SUFFIX" up
sudo -n ip netns exec "$FIREWALL_NS" sysctl -q -w net.ipv4.ip_forward=1

sudo -n ip -n "$CLIENT_NS" link set lo up
sudo -n ip -n "$CLIENT_NS" address add 10.231.1.2/24 dev eth0
sudo -n ip -n "$CLIENT_NS" address add 10.231.1.3/24 dev eth0
sudo -n ip -n "$CLIENT_NS" address add 10.231.1.4/24 dev eth0
sudo -n ip -n "$CLIENT_NS" link set eth0 up
sudo -n ip -n "$CLIENT_NS" route add default via 10.231.1.1

sudo -n ip -n "$SERVER_NS" link set lo up
sudo -n ip -n "$SERVER_NS" address add 198.51.100.2/24 dev eth0
sudo -n ip -n "$SERVER_NS" address add 198.51.100.3/24 dev eth0
sudo -n ip -n "$SERVER_NS" address add 198.51.100.4/24 dev eth0
sudo -n ip -n "$SERVER_NS" link set eth0 up
sudo -n ip -n "$SERVER_NS" route add default via 198.51.100.1

for port in 443 8080 9443; do
  sudo -n ip netns exec "$SERVER_NS" python3 -m http.server "$port" --bind 0.0.0.0 >"$TEST_ROOT/server-$port.log" 2>&1 &
done

firewall() {
  PATH="$MOCK_BIN:$PATH" LS_EGRESS_NFT_NETNS="$FIREWALL_NS" \
    LS_EGRESS_PROJECT_ROOT="$PROJECT_ROOT" LS_EGRESS_FIREWALL_STATE_FILE="$STATE_FILE" \
    LS_EGRESS_FIREWALL_STATE_UID="$(id -u)" LS_EGRESS_FIREWALL_STATE_GID="$(id -g)" \
    LS_EGRESS_FIREWALL_LOCK_FILE="$TEST_ROOT/firewall.lock" \
    LS_EGRESS_ENDPOINT_INVENTORY_FILE="$INVENTORY_FILE" \
    LS_EGRESS_UNKNOWN_ENDPOINTS_FILE="$UNKNOWN_ENDPOINTS_FILE" \
    LS_EGRESS_TEST_ENDPOINT_INVENTORY_FINGERPRINT="$INVENTORY_FINGERPRINT" \
    LS_EGRESS_FIREWALL_LOCK_WAIT_SECONDS="${MOCK_LOCK_WAIT_SECONDS:-5}" \
    LS_EGRESS_TEST_NOW_UNIX="${MOCK_NOW_UNIX:-2000000}" \
    LS_EGRESS_TEST_HOLD_LOCK_SECONDS="${MOCK_HOLD_LOCK_SECONDS:-0}" \
    LS_EGRESS_DNS_RETRY_ATTEMPTS=2 LS_EGRESS_DNS_RETRY_DELAY_SECONDS=0 \
    LS_EGRESS_CONTAINER_RETRY_ATTEMPTS=2 LS_EGRESS_CONTAINER_RETRY_DELAY_SECONDS=0 \
    MOCK_CONTAINER_FAILURE_CALLS="${MOCK_CONTAINER_FAILURE_CALLS:-0}" \
    MOCK_CONTAINER_COUNTER_FILE="$TEST_ROOT/container-counter" \
    "$FIREWALL" "$@"
}

firewall_with_runtime_state_path() {
  PATH="$MOCK_BIN:$PATH" LS_EGRESS_NFT_NETNS="$FIREWALL_NS" \
    LS_EGRESS_PROJECT_ROOT="$PROJECT_ROOT" \
    LS_EGRESS_FIREWALL_STATE_UID="$(id -u)" LS_EGRESS_FIREWALL_STATE_GID="$(id -g)" \
    LS_EGRESS_ENDPOINT_INVENTORY_FILE="$INVENTORY_FILE" \
    LS_EGRESS_TEST_ENDPOINT_INVENTORY_FINGERPRINT="$INVENTORY_FINGERPRINT" \
    LS_EGRESS_DNS_RETRY_ATTEMPTS=2 LS_EGRESS_DNS_RETRY_DELAY_SECONDS=0 \
    LS_EGRESS_CONTAINER_RETRY_ATTEMPTS=2 LS_EGRESS_CONTAINER_RETRY_DELAY_SECONDS=0 \
    MOCK_COORDINATOR_DATA_SOURCE="$TEST_ROOT/runtime-data" \
    "$FIREWALL" "$@"
}

assert_connects() {
  local namespace="$1" source="$2" url="$3"
  sudo -n ip netns exec "$namespace" curl -fsS --interface "$source" --connect-timeout 1 --max-time 2 "$url" >/dev/null
}

assert_blocked() {
  local namespace="$1" source="$2" url="$3"
  if sudo -n ip netns exec "$namespace" curl -fsS --interface "$source" --connect-timeout 1 --max-time 2 "$url" >/dev/null 2>&1; then
    echo "unexpected firewall bypass: namespace=$namespace source=$source url=$url" >&2
    exit 1
  fi
}

table_handle() {
  sudo -n ip netns exec "$FIREWALL_NS" nft -j list table inet mtd_backtest_ls_egress |
    jq -r '.nftables[] | select(.table? != null) | .table.handle'
}

set_csv() {
  local set_name="$1"
  sudo -n ip netns exec "$FIREWALL_NS" nft -j list set inet mtd_backtest_ls_egress "$set_name" |
    jq -r '[.nftables[] | select(.set? != null) | .set.elem[]?] | sort | join(",")'
}

for attempt in {1..20}; do
  if assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:443 2>/dev/null; then
    break
  fi
  [ "$attempt" -lt 20 ] || { echo "isolated HTTP servers did not become ready" >&2; exit 1; }
  sleep 0.05
done

# 상태 파일 기본 경로는 compose의 미래 기본값을 추측하지 않고, 실행 중 coordinator가
# 실제 읽는 writable /app/data bind를 따른다. 명시 override는 위 firewall() 경로가 보존한다.
mkdir -p "$TEST_ROOT/runtime-data"
firewall_with_runtime_state_path --bootstrap
test -f "$TEST_ROOT/runtime-data/repair-ledger/mtd-backtest-ls-egress-firewall.state.json"
grep -Fq '"reason":"deny_first_waiting_for_container_identity"' \
  "$TEST_ROOT/runtime-data/repair-ledger/mtd-backtest-ls-egress-firewall.state.json"

# Boot phase: empty source sets deny current and not-yet-observed destination IPs.
firewall --bootstrap
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:8080
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:443

# Refresh phase: only declared LS REST/WS sources open on the approved inventory.
# KIS 9443 remains independent through its own destination set.
firewall --apply
firewall --check
jq -e --arg inventory_fingerprint "$INVENTORY_FINGERPRINT" '
  .schema_version == 1 and .status == "ready" and
  (.policy_fingerprint | length == 64) and
  .endpoint_inventory_fingerprint == $inventory_fingerprint and
  .current_ls_dns_addresses == ["198.51.100.2"] and
  .dns_observed_at_unix == 2000000 and
  .missing_source_roles == [] and
  .verified_at_unix == .updated_at_unix and
  .ls_addresses == ["198.51.100.2", "198.51.100.3"] and
  .kis_addresses == ["198.51.100.4"] and
  .rest_sources == ["10.231.1.2"] and
  .ws_sources == ["10.231.1.2"]
' "$STATE_FILE" >/dev/null
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:8080
assert_blocked "$CLIENT_NS" 10.231.1.3 http://198.51.100.2:8080
assert_blocked "$CLIENT_NS" 10.231.1.3 http://198.51.100.3:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:9443
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:9443
assert_blocked "$CLIENT_NS" 10.231.1.3 http://198.51.100.3:9443
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:443
assert_connects "$FIREWALL_NS" 198.51.100.1 http://198.51.100.3:8080
assert_connects "$FIREWALL_NS" 198.51.100.1 http://198.51.100.3:9443
assert_connects "$FIREWALL_NS" 198.51.100.1 http://198.51.100.4:9443
assert_connects "$FIREWALL_NS" 198.51.100.1 http://198.51.100.3:443

# The current resolver answer is provenance, not kernel membership. It must be a
# non-empty subset of the reviewed inventory and belong to the verified refresh.
cp "$STATE_FILE" "$TEST_ROOT/ready-state.json"
jq '.current_ls_dns_addresses = ["198.51.100.9"]' \
  "$TEST_ROOT/ready-state.json" > "$STATE_FILE"
chmod 0640 "$STATE_FILE"
if firewall --check >"$TEST_ROOT/unapproved-state-check.log" 2>&1; then
  echo "unapproved current DNS state unexpectedly passed" >&2
  exit 1
fi
grep -Fq 'LS egress extended state is invalid' "$TEST_ROOT/unapproved-state-check.log"
MOCK_NOW_UNIX=2000000 MOCK_LS_IP=198.51.100.2 firewall --apply

# apply/check cannot read different state/kernel generations: the shared host lock
# serializes them, and lock timeout does not rewrite a ready state.
MOCK_HOLD_LOCK_SECONDS=2 firewall --check >"$TEST_ROOT/held-check.log" 2>&1 &
held_pid=$!
sleep 0.1
if MOCK_LOCK_WAIT_SECONDS=1 firewall --check >"$TEST_ROOT/contended-check.log" 2>&1; then
  echo "contended firewall operation unexpectedly bypassed the host lock" >&2
  exit 1
fi
grep -Fq 'could not acquire LS egress firewall operation lock' "$TEST_ROOT/contended-check.log"
grep -Fq '"status":"ready"' "$STATE_FILE"
wait "$held_pid"

# A→B→A rotating single-address answers never shrink the approved kernel set.
MOCK_NOW_UNIX=2000060 MOCK_LS_IP=198.51.100.3 firewall --apply
MOCK_NOW_UNIX=2000060 MOCK_LS_IP=198.51.100.3 firewall --check
[ "$(set_csv ls_ipv4)" = "198.51.100.2,198.51.100.3" ]
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:9443
MOCK_NOW_UNIX=2000120 MOCK_LS_IP=198.51.100.2 firewall --apply
[ "$(set_csv ls_ipv4)" = "198.51.100.2,198.51.100.3" ]
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:8080

# Time does not expire a reviewed address; DNS is a subset monitor only.
MOCK_NOW_UNIX=2000241 MOCK_LS_IP=198.51.100.2 firewall --apply
[ "$(set_csv ls_ipv4)" = "198.51.100.2,198.51.100.3" ]
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:9443

# Unknown C is journaled and blocked without changing the last verified kernel set.
if MOCK_NOW_UNIX=2000242 MOCK_LS_IP=198.51.100.9 firewall --apply; then
  echo "unapproved LS DNS answer unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"reason":"unapproved_ls_endpoint"' "$STATE_FILE"
jq -e 'select(.address == "198.51.100.9" and .reason == "unapproved_ls_endpoint")' "$UNKNOWN_ENDPOINTS_FILE" >/dev/null
[ "$(set_csv ls_ipv4)" = "198.51.100.2,198.51.100.3" ]
MOCK_NOW_UNIX=2000243 MOCK_LS_IP=198.51.100.2 firewall --apply
MOCK_NOW_UNIX=2000243

# Operators cannot widen the reviewed hard ceiling through environment config.
if LS_EGRESS_DNS_MAX_LS_ADDRESSES=9 firewall --apply; then
  echo "configured destination cap above the hard ceiling unexpectedly passed" >&2
  exit 1
fi
[ "$(set_csv ls_ipv4)" = "198.51.100.2,198.51.100.3" ]

# A prefix/range is not silently accepted as an interval element.
if MOCK_LS_IP=198.51.100.0/24 firewall --apply; then
  echo "LS prefix unexpectedly passed the individual-address contract" >&2
  exit 1
fi
grep -Fq '"status":"blocked"' "$STATE_FILE"
MOCK_LS_IP=198.51.100.2 firewall --apply

# A normal refresh keeps the existing table and never exposes an empty-set interval.
stable_handle="$(table_handle)"
connectivity_failures="$TEST_ROOT/connectivity-failures"
(
  for _ in {1..120}; do
    assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080 || printf 'failed\n' >>"$connectivity_failures"
  done
) &
connectivity_pid=$!
for _ in {1..8}; do
  firewall --apply >/dev/null
  [ "$(table_handle)" = "$stable_handle" ] || { echo "normal refresh replaced the table" >&2; exit 1; }
done
wait "$connectivity_pid"
[ ! -s "$connectivity_failures" ] || { echo "normal refresh interrupted an allowed connection" >&2; exit 1; }

# A bootstrap restart also preserves an already-valid kernel boundary and only closes app readiness.
firewall --bootstrap
[ "$(table_handle)" = "$stable_handle" ] || { echo "bootstrap replaced a valid table" >&2; exit 1; }
grep -Fq '"status":"blocked"' "$STATE_FILE"
firewall --apply

# KIS DNS failure preserves the last verified non-overlapping KIS set.
MOCK_KIS_DNS_MODE=fail firewall --apply
firewall --check
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.3:9443
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
[ "$(set_csv kis_ipv4)" = "198.51.100.4" ]
firewall --apply

# LS DNS failure preserves kernel rules but closes coordinator readiness.
if MOCK_DNS_MODE=fail firewall --apply; then
  echo "DNS failure unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"status":"blocked"' "$STATE_FILE"
grep -Fq '"reason":"dns_resolution_failed"' "$STATE_FILE"
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
firewall --apply

# A one-attempt recreation gap is absorbed inside the bounded retry budget.
rm -f "$TEST_ROOT/container-counter"
MOCK_CONTAINER_FAILURE_CALLS=1 firewall --apply
grep -Fq '"status":"ready"' "$STATE_FILE"
firewall --check

# A persistent container gap keeps a byte-identical, fresh, readback-verified ready
# state. In particular it must not forge a new verified_at or overwrite ready with blocked.
cp "$STATE_FILE" "$TEST_ROOT/before-container-gap.json"
if MOCK_CONTAINER_MODE=fail firewall --apply; then
  echo "container identity failure unexpectedly passed" >&2
  exit 1
fi
cmp "$TEST_ROOT/before-container-gap.json" "$STATE_FILE"
grep -Fq '"status":"ready"' "$STATE_FILE"
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
firewall --check

# The same failure cannot preserve an expired state: after the 180s budget it must
# close readiness and record the missing identities.
if MOCK_NOW_UNIX=2001000 MOCK_CONTAINER_MODE=fail firewall --apply; then
  echo "stale container identity failure unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"reason":"container_identity_failed"' "$STATE_FILE"
jq -e '.status == "blocked" and .verified_at_unix == 0 and .missing_source_roles == ["ls-coordinator:rest", "ls-coordinator:ws"]' "$STATE_FILE" >/dev/null
MOCK_NOW_UNIX=2001000 firewall --apply
firewall --apply

# Broker DNS overlap clears the KIS exception and leaves the application blocked.
if MOCK_KIS_IP=198.51.100.2 firewall --apply; then
  echo "LS/KIS DNS overlap unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"reason":"broker_dns_overlap"' "$STATE_FILE"
[ -z "$(set_csv kis_ipv4)" ]
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:9443
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
firewall --apply

# Exact membership, not element count, is the postcondition.
sudo -n ip netns exec "$FIREWALL_NS" nft -f - <<'EOF'
flush set inet mtd_backtest_ls_egress ls_ipv4
add element inet mtd_backtest_ls_egress ls_ipv4 { 198.51.100.2, 198.51.100.9 }
EOF
if firewall --check; then
  echo "same-count wrong LS set unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"reason":"postcondition_check_failed"' "$STATE_FILE"
firewall --apply

# A successful nft command followed by readback mismatch cannot write ready.
if LS_EGRESS_TEST_TAMPER_AFTER_APPLY=1 firewall --apply; then
  echo "postcondition tamper unexpectedly passed" >&2
  exit 1
fi
grep -Fq '"reason":"postcondition_verification_failed"' "$STATE_FILE"
firewall --apply

# A table deletion between preflight and update takes the one bounded rebuild path.
before_toctou_handle="$(table_handle)"
LS_EGRESS_TEST_DELETE_TABLE_BEFORE_UPDATE=1 firewall --apply
firewall --check
[ "$(table_handle)" != "$before_toctou_handle" ] || { echo "TOCTOU path did not rebuild the table" >&2; exit 1; }

# Static policy drift is not trusted; apply rebuilds rules and full elements together.
sudo -n ip netns exec "$FIREWALL_NS" nft -f - <<'EOF'
add rule inet mtd_backtest_ls_egress forward counter accept comment "MTD injected drift"
EOF
drift_handle="$(table_handle)"
firewall --apply
firewall --check
[ "$(table_handle)" != "$drift_handle" ] || { echo "static drift did not rebuild the table" >&2; exit 1; }

# With no table and no LS address, rebuild only an empty deny-first boundary.
sudo -n ip netns exec "$FIREWALL_NS" nft delete table inet mtd_backtest_ls_egress
if MOCK_DNS_MODE=fail firewall --apply; then
  echo "missing-table DNS failure unexpectedly passed" >&2
  exit 1
fi
sudo -n ip netns exec "$FIREWALL_NS" nft list table inet mtd_backtest_ls_egress >/dev/null
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_blocked "$CLIENT_NS" 10.231.1.2 http://198.51.100.4:9443
firewall --apply

# nftables.service start/reload/stop all flush the ruleset on this host. Simulate each
# command in the isolated namespace and prove the next bounded refresh rebuilds it.
for lifecycle in start reload stop; do
  sudo -n ip netns exec "$FIREWALL_NS" nft flush ruleset
  firewall --apply
  firewall --check
  assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
done

# Rollback removes only the isolated table; reapply reconstructs the deny-first boundary.
firewall --rollback
if sudo -n ip netns exec "$FIREWALL_NS" nft list table inet mtd_backtest_ls_egress >/dev/null 2>&1; then
  echo "rollback left the isolated table behind" >&2
  exit 1
fi
firewall --apply
assert_connects "$CLIENT_NS" 10.231.1.2 http://198.51.100.2:8080
assert_blocked "$CLIENT_NS" 10.231.1.3 http://198.51.100.3:8080

echo "LS egress reviewed inventory, atomic refresh, exact verifier, failure preservation, rebuild, lifecycle, and rollback matrix OK"
