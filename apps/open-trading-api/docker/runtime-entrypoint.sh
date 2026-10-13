#!/bin/sh
# Track D: create only the private root and exact mounted domains. Recreating the
# former flat layout or probing old paths would repopulate the retired host root.
set -eu

DATA_ROOT="${DATA_ROOT:-/app/data}"
DEFAULT_TEMPLATES_DIR="/opt/mytradingdesk/default-templates"

mkdir -p \
  "${DATA_ROOT}" \
  "${DATA_ROOT}/backtest-cache" \
  "${DATA_ROOT}/shared/market-trends" \
  "${DATA_ROOT}/shared/strategies" \
  "${DATA_ROOT}/backtester/mcp/jobs" \
  "${DATA_ROOT}/backtester/mcp/reports" \
  "${DATA_ROOT}/backtester/templates" \
  "${DATA_ROOT}/backtester/workspace"

if [ -d "${DEFAULT_TEMPLATES_DIR}" ]; then
  for template in "${DEFAULT_TEMPLATES_DIR}"/*.kis.yaml; do
    [ -e "${template}" ] || continue
    target="${DATA_ROOT}/backtester/templates/$(basename "${template}")"
    if [ ! -e "${target}" ]; then
      cp "${template}" "${target}"
    fi
  done
fi

exec "$@"
