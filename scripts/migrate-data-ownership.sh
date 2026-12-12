#!/usr/bin/env bash
# BT #97-b: hand the existing ./data tree to the non-root container user (APP_UID:APP_GID).
#
#   migrate-data-ownership.sh [--dry-run] [--uid N] [--gid N] [--root DIR] [--manifest FILE]
#   migrate-data-ownership.sh --rollback MANIFEST [--dry-run] [--root DIR]
#
# - Idempotent: entries already owned by uid:gid are neither changed nor recorded.
# - Never follows symlinks (find -P, chown -h) and never changes permission modes.
# - Reads only APP_UID/APP_GID/*_DATA_DIR from .env; no other key or value is read or printed.
# - Every target and every rollback path must stay inside --root (default: repository root).
# - Run as root (sudo) for a real migration; stop the services first (docs/deployment-runbook.md).
# - Test seam: MIGRATE_CHOWN overrides the chown command (default: chown).
set -euo pipefail

usage() {
  sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}
die_usage() { echo "migrate-data-ownership: $*" >&2; exit 2; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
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
  for i in "${!R_PATH[@]}"; do
    rows=$((rows + 1))
    p="${R_PATH[$i]}"
    if [ ! -e "$p" ] && [ ! -L "$p" ]; then skipped=$((skipped + 1)); continue; fi
    cur="$(stat -c '%u %g' -- "$p")"   # stat does not follow the final symlink without -L
    if [ "$cur" = "${R_UID[$i]} ${R_GID[$i]}" ]; then skipped=$((skipped + 1)); continue; fi
    if [ "$DRY_RUN" -eq 1 ]; then changed=$((changed + 1)); continue; fi
    if "$CHOWN_BIN" -h -- "${R_UID[$i]}:${R_GID[$i]}" "$p"; then changed=$((changed + 1)); else errors=$((errors + 1)); fi
  done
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
    line="${line%$'\r'}"
    [[ "$line" =~ ^(APP_UID|APP_GID|[A-Z_]+_DATA_DIR)=(.*)$ ]] || continue
    key="${BASH_REMATCH[1]}"; val="${BASH_REMATCH[2]}"
    val="${val%\"}"; val="${val#\"}"; val="${val%\'}"; val="${val#\'}"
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
for dir in "${ROOTS[@]:-}"; do
  [ -n "$dir" ] || continue
  seen=0; todo=0
  while IFS= read -r -d '' rec; do
    ouid="${rec%% *}"; rest="${rec#* }"; ogid="${rest%% *}"; path="${rest#* }"
    seen=$((seen + 1))
    [ -n "$MANIFEST_REAL" ] && [ "$path" = "$MANIFEST_REAL" ] && continue
    [ "$ouid" = "$TARGET_UID" ] && [ "$ogid" = "$TARGET_GID" ] && continue
    case "$path" in *$'\n'*) errors=$((errors + 1)); continue ;; esac
    todo=$((todo + 1))
    [ "$DRY_RUN" -eq 1 ] && continue
    printf '%s %s %s\n' "$ouid" "$ogid" "$path" >> "$MANIFEST"
    "$CHOWN_BIN" -h -- "$TARGET_UID:$TARGET_GID" "$path" || errors=$((errors + 1))
  done < <(find -P "$dir" -printf '%U %G %p\0')
  echo "dir ${dir#"$ROOT_REAL"/}: $seen entries, $todo to change"
  total_seen=$((total_seen + seen)); total_changed=$((total_changed + todo))
done

verb="changed"; [ "$DRY_RUN" -eq 1 ] && verb="would change"
echo "target $TARGET_UID:$TARGET_GID — $verb $total_changed of $total_seen entries, errors $errors"
if [ "$DRY_RUN" -eq 0 ]; then
  echo "manifest: $MANIFEST"
fi
[ "$errors" -eq 0 ] || exit 1
