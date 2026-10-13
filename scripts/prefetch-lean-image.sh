#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="${ROOT_DIR}/.env"

load_env_value() {
  local key="$1"
  local value

  if [[ ! -f "${ENV_FILE}" ]]; then
    return 0
  fi

  value="$(awk -v key="${key}" '
    /^[[:space:]]*#/ { next }
    /^[[:space:]]*$/ { next }
    {
      line = $0
      sub(/\r$/, "", line)
      eq = index(line, "=")
      if (eq == 0) {
        next
      }
      current_key = substr(line, 1, eq - 1)
      if (current_key != key) {
        next
      }
      print substr(line, eq + 1)
      exit
    }
  ' "${ENV_FILE}")"

  if [[ "${value}" == \"*\" && "${value}" == *\" ]]; then
    value="${value:1:${#value}-2}"
  elif [[ "${value}" == \'*\' && "${value}" == *\' ]]; then
    value="${value:1:${#value}-2}"
  fi

  printf '%s' "${value}"
}

LEAN_IMAGE="$(load_env_value LEAN_ENGINE_IMAGE)"
LEAN_IMAGE="${LEAN_IMAGE:-quantconnect/lean:latest}"

echo "Prefetching Lean image: ${LEAN_IMAGE}"
docker pull "${LEAN_IMAGE}"
echo "Lean image ready: ${LEAN_IMAGE}"
