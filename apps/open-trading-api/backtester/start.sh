#!/bin/bash
# Backtester UI Start Script
# Frontend: 3001, API Gateway: 3097
set -euo pipefail

# Get absolute path of script directory
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/_common.sh
source "${SCRIPT_DIR}/scripts/_common.sh"

echo "=== Backtester UI ==="
echo "Frontend: http://localhost:3001"
echo "API:      http://localhost:${API_GATEWAY_PORT:-3097}"
echo ""

# Kill existing frontend process on this port (only when lsof found one).
if command -v lsof >/dev/null 2>&1; then
  pids="$(lsof -ti:3001 2>/dev/null || true)"
  if [[ -n "${pids}" ]]; then
    # shellcheck disable=SC2086
    kill -9 ${pids} 2>/dev/null || true
  fi
fi

# Check API gateway availability
check_api_gateway_ready

# Ensure frontend deps are installed
if [ ! -d "$SCRIPT_DIR/frontend/node_modules" ]; then
  echo "[Frontend] node_modules not found, running npm install..."
  (cd "$SCRIPT_DIR/frontend" && npm install) || { echo "npm install failed. Run: cd frontend && npm install"; exit 1; }
fi

# Start frontend
cd "$SCRIPT_DIR/frontend"
echo "[Frontend] Starting on port 3001..."
npm run dev &
FRONTEND_PID=$!

echo ""
echo "Press Ctrl+C to stop all services"

# Cleanup on exit
trap "kill $FRONTEND_PID 2>/dev/null" EXIT

wait
