#!/bin/bash
# Strategy Builder UI Start Script
# Frontend: 3000, API Gateway: 3097

# Get absolute path of script directory
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"

echo "=== Strategy Builder UI ==="
echo "Frontend: http://localhost:3000"
echo "API:      http://localhost:${API_GATEWAY_PORT:-3097}"
echo ""

# Kill existing frontend process on this port
lsof -ti:3000 | xargs kill -9 2>/dev/null

# Check API gateway availability
if ! curl -fsS http://127.0.0.1:${API_GATEWAY_PORT:-3097}/health/ready >/dev/null 2>&1; then
  echo "[Warn] API Gateway가 실행 중이 아닙니다."
  echo "       먼저 루트에서 'make up' 또는 'docker compose up -d api-gateway core-engine' 를 실행하세요."
  echo ""
fi

# Ensure frontend deps are installed
if [ ! -d "$SCRIPT_DIR/frontend/node_modules" ]; then
  echo "[Frontend] node_modules not found, running npm install..."
  (cd "$SCRIPT_DIR/frontend" && npm install) || { echo "npm install failed. Run: cd frontend && npm install"; exit 1; }
fi

# Start frontend
cd "$SCRIPT_DIR/frontend"
echo "[Frontend] Starting on port 3000..."
npm run dev &
FRONTEND_PID=$!

echo ""
echo "Press Ctrl+C to stop all services"

# Cleanup on exit
trap "kill $FRONTEND_PID 2>/dev/null" EXIT

wait
