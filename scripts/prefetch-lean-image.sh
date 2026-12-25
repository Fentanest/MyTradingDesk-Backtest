#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="${ROOT_DIR}/.env"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/lib/env-parse.sh" ]]; then
  # shellcheck source=lib/env-parse.sh
  source "${SCRIPT_DIR}/lib/env-parse.sh"
else
  mtd_read_env_value() {
    local file="$1" wanted="$2" line value="" found=0
    [ -f "$file" ] || return 1
    while IFS= read -r line || [ -n "$line" ]; do
      mtd_parse_env_line "$line" 0 || continue
      [ "$MTD_ENV_KEY" = "$wanted" ] || continue
      value="$MTD_ENV_VALUE"; found=1
    done < "$file"
    [ "$found" = 1 ] || return 1
    printf '%s' "$value"
  }
  mtd_parse_env_line() {
    local line="${1:-}" inc="${2:-0}"
    MTD_ENV_KEY=""; MTD_ENV_VALUE=""
    line="${line%$'\r'}"; line="${line#"${line%%[![:space:]]*}"}"
    [ "${line:0:1}" = "#" ] && { [ "$inc" = 1 ] || return 1; line="${line#\#}"; line="${line#"${line%%[![:space:]]*}"}"; }
    [ -n "$line" ] || return 1
    case "$line" in export[[:space:]]*) line="${line#export}"; line="${line#"${line%%[![:space:]]*}"}" ;; esac
    case "$line" in *=*) ;; *) return 1 ;; esac
    local key="${line%%=*}" value="${line#*=}"
    [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || return 1
    if [ "${#value}" -ge 2 ]; then
      case "$value" in \"*\") value="${value:1:${#value}-2}" ;; \'*\') value="${value:1:${#value}-2}" ;; esac
    fi
    MTD_ENV_KEY="$key"; MTD_ENV_VALUE="$value"; return 0
  }
fi

LEAN_IMAGE="$(mtd_read_env_value "${ENV_FILE}" LEAN_ENGINE_IMAGE || true)"
LEAN_IMAGE="${LEAN_IMAGE:-quantconnect/lean@sha256:a6dae7702a0762f3f6d7a9754c4e53e53b92f80a49db50161fed8e5dd94eaae4}"

echo "Prefetching Lean image: ${LEAN_IMAGE}"
docker pull "${LEAN_IMAGE}"
echo "Lean image ready: ${LEAN_IMAGE}"
