#!/bin/bash
# MyTradingDesk Backtest MCP Server 시작 스크립트
# 사용법: bash scripts/start_mcp.sh [PORT]
#
# 환경변수:
#   MCP_PORT  — 포트 (기본 3846)
#   MCP_HOST  — 바인드 주소 (기본 127.0.0.1)

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
P2_DIR="$(dirname "$SCRIPT_DIR")"
# shellcheck source=_common.sh
source "${SCRIPT_DIR}/_common.sh"

PORT="${1:-${MCP_PORT:-3846}}"
HOST="${MCP_HOST:-127.0.0.1}"

echo "========================================"
echo " MyTradingDesk Backtest MCP Server"
echo " transport : streamable-http"
echo " address   : http://${HOST}:${PORT}/mcp"
echo " health    : http://${HOST}:${PORT}/health"
echo "========================================"

cd "$P2_DIR"

check_api_gateway_ready

# .env 로드 (있으면) — source 하지 않고 안전 파서로 키/값만 읽는다.
REPO_ROOT="$(cd "$P2_DIR/../../.." && pwd)"
if [ -f "${REPO_ROOT}/scripts/lib/env-parse.sh" ]; then
    # shellcheck source=lib/env-parse.sh
    source "${REPO_ROOT}/scripts/lib/env-parse.sh"
    if [ -f ".env" ]; then
        mtd_load_env_file ".env"
        echo "[.env] 환경변수 로드 완료"
    fi
elif [ -f ".env" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
        line="${line%$'\r'}"
        line="${line#"${line%%[![:space:]]*}"}"
        case "$line" in
            ""|\#*) continue ;;
            export[[:space:]]*) line="${line#export}"; line="${line#"${line%%[![:space:]]*}"}" ;;
        esac
        case "$line" in *=*) ;; *) continue ;; esac
        key="${line%%=*}"
        value="${line#*=}"
        [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || continue
        if [ "${#value}" -ge 2 ]; then
            case "$value" in \"*\") value="${value:1:${#value}-2}" ;; \'*\') value="${value:1:${#value}-2}" ;; esac
        fi
        export "${key}=${value}"
    done < ".env"
    echo "[.env] 환경변수 로드 완료"
fi

if [ -n "${PYTHON_BIN:-}" ]; then
    MCP_PYTHON="$PYTHON_BIN"
elif [ -x ".venv-tests/bin/python" ]; then
    MCP_PYTHON=".venv-tests/bin/python"
else
    MCP_PYTHON="python3"
fi

MCP_HOST="$HOST" MCP_PORT="$PORT" \
    "$MCP_PYTHON" -m kis_mcp.server
