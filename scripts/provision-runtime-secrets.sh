#!/usr/bin/env bash
# Compose가 참조하는 로컬 secret 파일을 값 출력 없이 최초 1회 생성한다.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LS_SECRET_ROOT="${LS_COORDINATOR_SECRETS_DIR:-$PROJECT_ROOT/data/secrets/ls-coordinator}"
OPERATOR_SECRET="${OPERATOR_TOKEN_HOST_FILE:-$PROJECT_ROOT/data/secrets/api-gateway/operator-token}"

provision() {
  local target="$1"
  if [ -s "$target" ]; then
    chmod 0640 "$target"
    return
  fi
  install -d -m 0750 "$(dirname "$target")"
  local temporary
  temporary="$(mktemp "$(dirname "$target")/.runtime-secret.XXXXXX")"
  python3 -c 'import secrets,sys; sys.stdout.write(secrets.token_hex(32))' > "$temporary"
  chmod 0640 "$temporary"
  mv -n "$temporary" "$target" || true
  [ ! -e "$temporary" ] || rm -f "$temporary"
  chmod 0640 "$target"
}

provision "$LS_SECRET_ROOT/ls-coordinator-api-gateway.key"
provision "$LS_SECRET_ROOT/ls-coordinator-core-engine.key"
provision "$LS_SECRET_ROOT/ls-coordinator-ingestion.key"
provision "$OPERATOR_SECRET"
printf '%s\n' "runtime secret files ready (values not displayed)"
