#!/usr/bin/env bash
# BT #97-b: hand the existing ./data tree to the non-root container user (APP_UID:APP_GID).
#
#   migrate-data-ownership.sh [--dry-run] [--uid N] [--gid N] [--root DIR] [--manifest FILE]
#   migrate-data-ownership.sh --rollback MANIFEST [--dry-run] [--root DIR]
#
# - Idempotent: entries already owned by uid:gid are neither changed nor recorded.
# - Never follows symlinks (find -P, chown -h) and never changes permission modes.
# - Reads only APP_UID/APP_GID/*_DATA_DIR/SEC_EGRESS_DIAGNOSTICS_HOST_DIR/LS_COORDINATOR_SECRETS_DIR from .env; no other key or value is read or printed.
# - Every target and every rollback path must stay inside --root (default: repository root).
# - Run as root (sudo), also for --dry-run: root-owned 0750 dirs make find fail, which fails the run (exit 1).
#   Stop the services first for a real migration; stop the services first (docs/deployment-runbook.md).
# - Test seam: MIGRATE_CHOWN overrides the chown command (default: chown).
set -euo pipefail

usage() {
  sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}
die_usage() { echo "migrate-data-ownership: $*" >&2; exit 2; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/env-parse.sh" ]]; then
  # shellcheck source=lib/env-parse.sh
  source "${SCRIPT_DIR}/lib/env-parse.sh"
else
  mtd_parse_env_line() {
    local line="${1:-}"
    MTD_ENV_KEY=""; MTD_ENV_VALUE=""
    line="${line%$'\r'}"; line="${line#"${line%%[![:space:]]*}"}"
    case "${line}" in *=*) ;; *) return 1 ;; esac
    local key="${line%%=*}" value="${line#*=}"
    [[ "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || return 1
    MTD_ENV_KEY="${key}"; MTD_ENV_VALUE="${value}"
    return 0
  }
fi
CHOWN_BIN="${MIGRATE_CHOWN:-chown}"
DRY_RUN=0
UID_ARG=""
GID_ARG=""
MANIFEST=""
ROLLBACK=""

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --uid) [ $# -ge 2 ] || die_usage "--uid needs a value"; UID_ARG="$2"; shift 2 ;;
    --gid) [ $# -ge 2 ] || die_usage "--gid needs a value"; GID_ARG="$2"; shift 2 ;;
    --root) [ $# -ge 2 ] || die_usage "--root needs a value"; ROOT="$2"; shift 2 ;;
    --manifest) [ $# -ge 2 ] || die_usage "--manifest needs a value"; MANIFEST="$2"; shift 2 ;;
    --rollback) [ $# -ge 2 ] || die_usage "--rollback needs a manifest path"; ROLLBACK="$2"; shift 2 ;;
    -h|--help) usage ;;
    *) die_usage "unknown argument: $1" ;;
  esac
done

is_num() { [[ "$1" =~ ^[0-9]+$ ]]; }
BATCH_SIZE="${MIGRATE_BATCH_SIZE:-500}"
is_num "$BATCH_SIZE" && [ "$BATCH_SIZE" -ge 1 ] || die_usage "MIGRATE_BATCH_SIZE must be an integer >= 1"

[ -d "$ROOT" ] || die_usage "--root is not a directory"
ROOT_REAL="$(realpath -e -- "$ROOT")"

# True when $1 (an absolute path) is lexically free of '..' and resolves, symlinks included,
# to itself under ROOT_REAL. A path whose existing parent chain contains a symlink is refused.
inside_root() {
  local p="$1"
  case "$p" in /*) ;; *) return 1 ;; esac
  case "$p" in */..|*/../*|../*) return 1 ;; esac
  case "$p" in "$ROOT_REAL"/*) ;; *) return 1 ;; esac
  local parent resolved
  parent="$(dirname -- "$p")"
  [ -d "$parent" ] || return 0   # nothing to follow yet; a missing path is simply skipped later
  resolved="$(realpath -e -- "$parent")" || return 1
  case "$resolved" in "$ROOT_REAL"|"$ROOT_REAL"/*) return 0 ;; *) return 1 ;; esac
}

# ---------------------------------------------------------------- rollback
if [ -n "$ROLLBACK" ]; then
  [ -f "$ROLLBACK" ] || die_usage "manifest not found"
  rows=0; skipped=0; changed=0; errors=0
  declare -a R_UID=() R_GID=() R_PATH=()
  # Validate the whole manifest before touching anything.
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    ouid="${line%% *}"; rest="${line#* }"
    ogid="${rest%% *}"; opath="${rest#* }"
    is_num "$ouid" && is_num "$ogid" && [ "$rest" != "$line" ] && [ "$opath" != "$rest" ] \
      || die_usage "malformed manifest row"
    inside_root "$opath" || die_usage "manifest path escapes --root or contains '..'"
    R_UID+=("$ouid"); R_GID+=("$ogid"); R_PATH+=("$opath")
  done < "$ROLLBACK"
  declare -a RB=()
  rb_owner=""
  flush_rollback() {
    [ "${#RB[@]}" -gt 0 ] || return 0
    if "$CHOWN_BIN" -h -- "$rb_owner" "${RB[@]}"; then changed=$((changed + ${#RB[@]}))
    else
      local one
      for one in "${RB[@]}"; do
        if "$CHOWN_BIN" -h -- "$rb_owner" "$one"; then changed=$((changed + 1)); else errors=$((errors + 1)); fi
      done
    fi
    RB=()
  }
  for i in "${!R_PATH[@]}"; do
    rows=$((rows + 1))
    p="${R_PATH[$i]}"
    if [ ! -e "$p" ] && [ ! -L "$p" ]; then skipped=$((skipped + 1)); continue; fi
    cur="$(stat -c '%u %g' -- "$p")"   # stat does not follow the final symlink without -L
    if [ "$cur" = "${R_UID[$i]} ${R_GID[$i]}" ]; then skipped=$((skipped + 1)); continue; fi
    if [ "$DRY_RUN" -eq 1 ]; then changed=$((changed + 1)); continue; fi
    cur_owner="${R_UID[$i]}:${R_GID[$i]}"
    if [ "${#RB[@]}" -gt 0 ] && { [ "$cur_owner" != "$rb_owner" ] || [ "${#RB[@]}" -ge "$BATCH_SIZE" ]; }; then flush_rollback; fi
    rb_owner="$cur_owner"; RB+=("$p")
  done
  flush_rollback
  mode="restored"; [ "$DRY_RUN" -eq 1 ] && mode="would restore"
  echo "rollback: $rows manifest rows, $mode $changed, unchanged/missing $skipped, errors $errors"
  [ "$errors" -eq 0 ] || exit 1
  exit 0
fi

# ---------------------------------------------------------------- configuration
# Only whitelisted keys are ever read from .env.
declare -A CFG=()
read_env_file() {
  local f="$1" line key val
  [ -f "$f" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    mtd_parse_env_line "$line" 0 || continue
    key="$MTD_ENV_KEY"; val="$MTD_ENV_VALUE"
    [[ "$key" =~ ^(APP_UID|APP_GID|SEC_EGRESS_DIAGNOSTICS_HOST_DIR|LS_COORDINATOR_SECRETS_DIR|[A-Z_]+_DATA_DIR)$ ]] || continue
    CFG["$key"]="$val"
  done < "$f"
}
read_env_file "$ROOT_REAL/.env"

cfg() {  # cfg KEY DEFAULT — process environment wins, then .env, then the compose default
  local key="$1" def="$2"
  if [ -n "${!key:-}" ]; then printf '%s' "${!key}"
  elif [ -n "${CFG[$key]:-}" ]; then printf '%s' "${CFG[$key]}"
  else printf '%s' "$def"; fi
}

TARGET_UID="${UID_ARG:-$(cfg APP_UID 1000)}"
TARGET_GID="${GID_ARG:-$(cfg APP_GID 1000)}"
is_num "$TARGET_UID" || die_usage "uid must be a non-negative integer"
is_num "$TARGET_GID" || die_usage "gid must be a non-negative integer"

DIR_KEYS=(
  "API_GATEWAY_DATA_DIR ./data/api-gateway"
  "BACKTESTER_DATA_DIR ./data/backtester"
  "CANDLE_STORE_DATA_DIR ./data/candle-store/equity"
  "CANDLE_INDEX_DATA_DIR ./data/candle-store/index"
  "CANDLE_BONDS_DATA_DIR ./data/candle-store/bonds"
  "CANDLE_DERIVATIVES_DATA_DIR ./data/candle-store/derivatives"
  "INVESTOR_FLOW_DATA_DIR ./data/candle-store/investor-flow"
  "CORE_ENGINE_DATA_DIR ./data/core-engine"
  "DIAGNOSTICS_DATA_DIR ./data/diagnostics"
  "KIS_REIMPORT_DATA_DIR ./data/kis-reimport"
  "NXT_ARCHIVER_DATA_DIR ./data/nxt-archiver"
  "OPERATIONS_DATA_DIR ./data/operations"
  "SHARED_DATA_DIR ./data/shared"
  "SEC_EGRESS_DIAGNOSTICS_HOST_DIR ./data/diagnostics/sec-egress"
  "LS_COORDINATOR_SECRETS_DIR ./data/secrets/ls-coordinator"
  "SECRETS ./data/secrets"
)

abs_dir() {  # relative values are relative to ROOT; drop trailing slashes
  local v="$1"
  case "$v" in /*) ;; *) v="$ROOT_REAL/${v#./}" ;; esac
  while [ "${#v}" -gt 1 ] && [ "${v%/}" != "$v" ]; do v="${v%/}"; done
  printf '%s' "$v"
}

declare -a TARGETS=()
OPS_DIR=""
for entry in "${DIR_KEYS[@]}"; do
  key="${entry%% *}"; def="${entry#* }"
  if [ "$key" = "SECRETS" ]; then val="$def"; else val="$(cfg "$key" "$def")"; fi
  dir="$(abs_dir "$val")"
  [ "$key" = "OPERATIONS_DATA_DIR" ] && OPS_DIR="$dir"
  if [ ! -d "$dir" ] && [ ! -L "$dir" ]; then echo "skip (missing): $key"; continue; fi
  if [ -L "$dir" ] || ! inside_root "$dir"; then
    echo "skip (symlink or outside --root; rerun with a wider --root if intended): $key"; continue
  fi
  dup=0
  for t in "${TARGETS[@]:-}"; do [ "$t" = "$dir" ] && dup=1; done
  [ "$dup" -eq 1 ] || TARGETS+=("$dir")
done

# Drop targets nested inside another target: the outer walk already covers them.
declare -a ROOTS=()
for t in "${TARGETS[@]:-}"; do
  [ -n "$t" ] || continue
  nested=0
  for o in "${TARGETS[@]}"; do
    [ "$o" != "$t" ] && case "$t" in "$o"/*) nested=1 ;; esac
  done
  [ "$nested" -eq 1 ] || ROOTS+=("$t")
done

if [ "$DRY_RUN" -eq 0 ]; then
  if [ -z "$MANIFEST" ]; then
    stamp="$(date -u +%Y%m%dT%H%M%SZ)"
    MANIFEST="${OPS_DIR:-$ROOT_REAL/data/operations}/ownership-migration-$stamp.manifest"
  fi
  mkdir -p -- "$(dirname -- "$MANIFEST")"
  : > "$MANIFEST"
  MANIFEST_REAL="$(realpath -m -- "$MANIFEST")"
else
  MANIFEST_REAL=""
fi

# ---------------------------------------------------------------- walk
total_changed=0; total_seen=0; errors=0
find_failed() {
  errors=$((errors + 1))
  echo "migrate-data-ownership: find failed on ${1#"$ROOT_REAL"/}; rerun with sudo if root-owned 0750 directories exist" >&2
}
declare -a BATCH=() BATCH_ROWS=()
flush_batch() {
  [ "${#BATCH[@]}" -gt 0 ] || return 0
  printf '%s\n' "${BATCH_ROWS[@]}" >> "$MANIFEST"
  if ! "$CHOWN_BIN" -h -- "$TARGET_UID:$TARGET_GID" "${BATCH[@]}"; then
    local one
    for one in "${BATCH[@]}"; do
      "$CHOWN_BIN" -h -- "$TARGET_UID:$TARGET_GID" "$one" || errors=$((errors + 1))
    done
  fi
  BATCH=(); BATCH_ROWS=()
}
for dir in "${ROOTS[@]:-}"; do
  [ -n "$dir" ] || continue
  seen=0; todo=0
  if [ "$DRY_RUN" -eq 1 ]; then
    # One find + one awk pass; pipefail turns an unreadable directory into a failure.
    if counts="$(find -P "$dir" -printf '%U %G\n' | awk -v u="$TARGET_UID" -v g="$TARGET_GID" \
        '{s++; if ($1 != u || $2 != g) t++} END {print s + 0, t + 0}')"; then :; else find_failed "$dir"; fi
    seen="${counts%% *}"; todo="${counts#* }"
    if nl="$(find -P "$dir" \( ! -uid "$TARGET_UID" -o ! -gid "$TARGET_GID" \) -path $'*\n*' -printf '.' 2>/dev/null | wc -c)"; then
      errors=$((errors + nl)); todo=$((todo - nl))
    fi
  else
    if seen="$(find -P "$dir" -printf '.\n' | wc -l)"; then :; else find_failed "$dir"; fi
    exec 3< <(find -P "$dir" \( ! -uid "$TARGET_UID" -o ! -gid "$TARGET_GID" \) -printf '%U %G %p\0')
    find_pid=$!
    while IFS= read -r -d '' rec <&3; do
      ouid="${rec%% *}"; rest="${rec#* }"; ogid="${rest%% *}"; path="${rest#* }"
      [ "$path" = "$MANIFEST_REAL" ] && continue
      case "$path" in *$'\n'*) errors=$((errors + 1)); continue ;; esac
      todo=$((todo + 1))
      BATCH+=("$path"); BATCH_ROWS+=("$ouid $ogid $path")
      [ "${#BATCH[@]}" -lt "$BATCH_SIZE" ] || flush_batch
    done
    exec 3<&-
    flush_batch
    wait "$find_pid" || find_failed "$dir"
  fi
  echo "dir ${dir#"$ROOT_REAL"/}: $seen entries, $todo to change"
  total_seen=$((total_seen + seen)); total_changed=$((total_changed + todo))
done

verb="changed"; [ "$DRY_RUN" -eq 1 ] && verb="would change"
echo "target $TARGET_UID:$TARGET_GID — $verb $total_changed of $total_seen entries, errors $errors"
if [ "$DRY_RUN" -eq 0 ]; then
  echo "manifest: $MANIFEST"
fi
[ "$errors" -eq 0 ] || exit 1
