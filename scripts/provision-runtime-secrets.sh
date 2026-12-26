#!/usr/bin/env bash
# Compose가 참조하는 로컬 secret 파일을 값 출력 없이 최초 1회 생성한다.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LS_SECRET_ROOT="${LS_COORDINATOR_SECRETS_DIR:-$PROJECT_ROOT/data/secrets/ls-coordinator}"
OPERATOR_SECRET="${OPERATOR_TOKEN_HOST_FILE:-$PROJECT_ROOT/data/secrets/api-gateway/operator-token}"

# shellcheck source=lib/secret-provision.sh
source "${PROJECT_ROOT}/scripts/lib/secret-provision.sh"

provision() {
  provision_hex_secret "$1" 'import secrets,sys; sys.stdout.write(secrets.token_hex(32))'
}

provision "$LS_SECRET_ROOT/ls-coordinator-api-gateway.key"
provision "$LS_SECRET_ROOT/ls-coordinator-core-engine.key"
provision "$LS_SECRET_ROOT/ls-coordinator-ingestion.key"
provision "$OPERATOR_SECRET"
printf '%s\n' "runtime secret files ready (values not displayed)"
