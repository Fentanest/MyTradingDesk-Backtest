#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
API_BASE_URL="${API_BASE_URL:-http://127.0.0.1:${API_GATEWAY_PORT:-3097}}"
SYMBOL="${SYMBOL:-005930}"
PRESET_START_DATE="${PRESET_START_DATE:-2026-03-02}"
PRESET_END_DATE="${PRESET_END_DATE:-2026-05-20}"
CUSTOM_START_DATE="${CUSTOM_START_DATE:-2026-01-02}"
CUSTOM_END_DATE="${CUSTOM_END_DATE:-2026-05-20}"
MODE="${MODE:-prod}"
POLL_SECONDS="${POLL_SECONDS:-5}"
TIMEOUT_SECONDS="${TIMEOUT_SECONDS:-1800}"

MOMENTUM_TEMPLATE="${ROOT_DIR}/apps/open-trading-api/backtester/templates/momentum.kis.yaml"

if [[ ! -f "${MOMENTUM_TEMPLATE}" ]]; then
  echo "모멘텀 템플릿을 찾을 수 없습니다: ${MOMENTUM_TEMPLATE}" >&2
  exit 1
fi

python3 - "$API_BASE_URL" "$SYMBOL" "$PRESET_START_DATE" "$PRESET_END_DATE" "$CUSTOM_START_DATE" "$CUSTOM_END_DATE" "$MODE" "$POLL_SECONDS" "$TIMEOUT_SECONDS" "$MOMENTUM_TEMPLATE" <<'PY'
import json
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

(
    api_base_url,
    symbol,
    preset_start,
    preset_end,
    custom_start,
    custom_end,
    mode,
    poll_seconds,
    timeout_seconds,
    momentum_template,
) = sys.argv[1:]

poll_seconds = int(poll_seconds)
timeout_seconds = int(timeout_seconds)
template_content = Path(momentum_template).read_text(encoding="utf-8")


def request_json(method: str, path: str, payload: dict | None = None) -> dict:
    data = None
    headers = {}
    if payload is not None:
        data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(api_base_url + path, data=data, method=method, headers=headers)
    with urllib.request.urlopen(req, timeout=60) as response:
        return json.loads(response.read().decode("utf-8"))


def wait_job(job_id: str) -> dict:
    deadline = time.time() + timeout_seconds
    while time.time() < deadline:
        status = request_json("GET", f"/api/backtest/{job_id}/status")
        data = status.get("data") or {}
        state = data.get("state")
        progress = data.get("progress")
        print(f"[{job_id}] state={state} progress={progress}")
        if state == "completed":
            return request_json("GET", f"/api/backtest/{job_id}/result")
        if state == "failed":
            raise SystemExit(f"job failed: {json.dumps(data, ensure_ascii=False)}")
        time.sleep(poll_seconds)
    raise SystemExit(f"timeout waiting for job {job_id}")


def submit_and_wait(name: str, payload: dict) -> None:
    print(f"==> submit {name}")
    response = request_json("POST", "/api/backtest/run", payload)
    job_id = response["job_id"]
    print(f"submitted {name}: {job_id}")
    result = wait_job(job_id)
    data = result.get("data") or {}
    print(
        json.dumps(
            {
                "name": name,
                "job_id": job_id,
                "strategy_name": data.get("strategy_name"),
                "interval": data.get("interval"),
                "final_capital": data.get("final_capital"),
                "net_profit_percent": data.get("net_profit_percent"),
                "trades_count": data.get("trades_count"),
            },
            ensure_ascii=False,
            indent=2,
        )
    )


submit_and_wait(
    "preset-sma",
    {
        "strategy_id": "sma_crossover",
        "symbols": [symbol],
        "start_date": preset_start,
        "end_date": preset_end,
        "interval": "1d",
        "initial_capital": 100000000,
        "mode": mode,
    },
)

submit_and_wait(
    "custom-momentum",
    {
        "yaml_content": template_content,
        "symbols": [symbol],
        "start_date": custom_start,
        "end_date": custom_end,
        "interval": "1d",
        "initial_capital": 100000000,
        "mode": mode,
    },
)
PY
