#!/usr/bin/env bash
# Shared helpers for backtester dev launchers (start.sh / scripts/start_mcp.sh).
# Sourced, not executed directly.

check_api_gateway_ready() {
  local url="http://127.0.0.1:${API_GATEWAY_PORT:-3097}/health/ready"
  if ! curl -fsS "${url}" >/dev/null 2>&1; then
    echo "[Warn] API Gateway가 실행 중이 아닙니다."
    echo "       먼저 레포 루트에서 'docker compose up -d api-gateway core-engine' 를 실행하세요."
    echo ""
  fi
}
