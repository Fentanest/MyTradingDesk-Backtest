#!/usr/bin/env python3
"""Run or render intraday backtest smoke requests from the execution manifest.

Default behavior is dry-run: render the request plan and concrete HTTP targets.
Use `--execute` to actually submit backtest jobs to the API gateway / Lean stack.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path
from typing import Any
from urllib.parse import quote

import httpx


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

from lean_backend.schemas import BacktestRunRequest
from validation.build_intraday_execution_manifest import (  # type: ignore
    DEFAULT_MATRIX_PATH,
    DEFAULT_TEMPLATES_DIR,
    build_manifest,
    load_matrix,
)


DEFAULT_BASE_URL = f"http://127.0.0.1:{os.environ.get('API_GATEWAY_PORT', '3097')}"


def load_manifest(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def normalize_base_url(base_url: str) -> str:
    return base_url.rstrip("/")


def run_url(base_url: str, mode: str) -> str:
    return f"{normalize_base_url(base_url)}/api/backtest/run?mode={quote(mode)}"


def status_url(base_url: str, job_id: str) -> str:
    return f"{normalize_base_url(base_url)}/api/backtest/{quote(job_id)}/status"


def result_url(base_url: str, job_id: str) -> str:
    return f"{normalize_base_url(base_url)}/api/backtest/{quote(job_id)}/result"


def build_backtest_payload(
    run: dict[str, Any],
    *,
    start_date: str,
    end_date: str,
    mode: str,
    initial_capital: float,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
    broker: str | None = None,
) -> dict[str, Any]:
    request = BacktestRunRequest(
        strategy_id=run["strategy_id"],
        symbols=list(run.get("symbols") or []),
        start_date=start_date,
        end_date=end_date,
        interval=run["signal_timeframe"],
        initial_capital=initial_capital,
        commission_rate=commission_rate,
        tax_rate=tax_rate,
        slippage=slippage,
        broker=broker,
        mode=mode,
    )
    return request.model_dump(exclude_none=True)


def build_curl_command(url: str, payload: dict[str, Any]) -> str:
    return (
        "curl -sS -X POST "
        f"'{url}' "
        "-H 'Content-Type: application/json' "
        f"--data '{json.dumps(payload, ensure_ascii=False)}'"
    )


def build_smoke_plan(
    manifest: dict[str, Any],
    *,
    base_url: str,
    mode: str,
    start_date: str,
    end_date: str,
    initial_capital: float,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
    strategy_ids: set[str] | None = None,
    broker: str | None = None,
) -> dict[str, Any]:
    runs: list[dict[str, Any]] = []
    for run in manifest.get("backtest_smoke_runs", []):
        strategy_id = run["strategy_id"]
        if strategy_ids and strategy_id not in strategy_ids:
            continue
        run_costs = run.get("backtest_costs") or {}
        # 생략(None)은 서버 비용 기본표 — 0 으로 바꾸지 않는다.
        effective_commission_rate = run_costs.get("commission_rate", commission_rate)
        effective_tax_rate = run_costs.get("tax_rate", tax_rate)
        effective_slippage = run_costs.get("slippage", slippage)
        effective_broker = run_costs.get("broker", broker)
        payload = build_backtest_payload(
            run,
            start_date=start_date,
            end_date=end_date,
            mode=mode,
            initial_capital=initial_capital,
            commission_rate=effective_commission_rate,
            tax_rate=effective_tax_rate,
            slippage=effective_slippage,
            broker=effective_broker,
        )
        url = run_url(base_url, mode)
        runs.append(
            {
                "strategy_id": strategy_id,
                "signal_timeframe": run["signal_timeframe"],
                "symbols": run.get("symbols", []),
                "checks": run.get("checks", []),
                "template_path": run.get("template_path"),
                "execution_costs_pct": run.get("execution_costs_pct") or {},
                "effective_costs": {
                    "commission_rate": effective_commission_rate,
                    "tax_rate": effective_tax_rate,
                    "slippage": effective_slippage,
                    "broker": effective_broker,
                },
                "payload": payload,
                "run_url": url,
                "curl": build_curl_command(url, payload),
            }
        )

    watchbot_runs = [
        run
        for run in manifest.get("watchbot_invariant_runs", [])
        if not strategy_ids or run["strategy_id"] in strategy_ids
    ]

    return {
        "version": manifest.get("version", "unknown"),
        "description": manifest.get("description", "").strip(),
        "base_url": normalize_base_url(base_url),
        "mode": mode,
        "start_date": start_date,
        "end_date": end_date,
        "backtest_smoke_runs": runs,
        "watchbot_invariant_runs": watchbot_runs,
    }


def execute_plan(
    plan: dict[str, Any],
    *,
    timeout_seconds: float,
    poll_interval_seconds: float,
) -> dict[str, Any]:
    client = httpx.Client(timeout=timeout_seconds)
    executed: list[dict[str, Any]] = []
    try:
        for run in plan.get("backtest_smoke_runs", []):
            submit_response = client.post(run["run_url"], json=run["payload"])
            submit_response.raise_for_status()
            submit_payload = submit_response.json()
            job_id = str(submit_payload.get("job_id") or "").strip()
            if not job_id:
                raise RuntimeError(f"{run['strategy_id']}: backtest submit response is missing job_id")

            final_state = "running"
            status_payload: dict[str, Any] = {}
            result_payload: dict[str, Any] | None = None

            while True:
                status_response = client.get(status_url(plan["base_url"], job_id))
                status_response.raise_for_status()
                raw_status = status_response.json()
                status_payload = raw_status.get("data") or {}
                final_state = str(status_payload.get("state") or "")
                if final_state in {"completed", "failed"}:
                    break
                time.sleep(poll_interval_seconds)

            if final_state == "completed":
                result_response = client.get(result_url(plan["base_url"], job_id))
                result_response.raise_for_status()
                result_payload = result_response.json()

            executed.append(
                {
                    "strategy_id": run["strategy_id"],
                    "job_id": job_id,
                    "state": final_state,
                    "status": status_payload,
                    "result": result_payload,
                }
            )
    finally:
        client.close()

    return {
        "version": plan.get("version", "unknown"),
        "base_url": plan["base_url"],
        "mode": plan["mode"],
        "start_date": plan["start_date"],
        "end_date": plan["end_date"],
        "executed_runs": executed,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Render or run intraday smoke backtests from the execution manifest")
    parser.add_argument("--manifest", help="Path to a prebuilt intraday execution manifest JSON")
    parser.add_argument("--matrix", default=str(DEFAULT_MATRIX_PATH), help="Path to the intraday preset matrix JSON")
    parser.add_argument("--templates", default=str(DEFAULT_TEMPLATES_DIR), help="Path to the preset templates directory")
    parser.add_argument("--base-url", default=DEFAULT_BASE_URL, help="Base URL of the API gateway or Lean backtester")
    parser.add_argument("--mode", default="prod", help="Trading mode query/body value")
    parser.add_argument("--start-date", required=True, help="Smoke run start date (YYYY-MM-DD)")
    parser.add_argument("--end-date", required=True, help="Smoke run end date (YYYY-MM-DD)")
    parser.add_argument("--strategy-id", action="append", default=[], help="Limit to specific strategy_id (repeatable)")
    parser.add_argument("--initial-capital", type=float, default=100_000_000, help="Initial capital for smoke runs")
    parser.add_argument("--commission-rate", type=float, default=None, help="Commission rate (omit = official basic rate table)")
    parser.add_argument("--tax-rate", type=float, default=None, help="Sell tax rate (omit = per-instrument basic rate)")
    parser.add_argument("--slippage", type=float, default=None, help="Slippage rate (omit = 0)")
    parser.add_argument("--broker", default=None, help="Broker id for commission defaults (kiwoom/toss/ls/kis_bankis/kis_branch)")
    parser.add_argument("--timeout-seconds", type=float, default=30.0, help="HTTP timeout for each request")
    parser.add_argument("--poll-interval-seconds", type=float, default=2.0, help="Polling interval when --execute is used")
    parser.add_argument("--execute", action="store_true", help="Actually submit/poll/result the smoke backtests")
    parser.add_argument("--output", default="-", help="Output path for rendered plan/result JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    if args.manifest:
        manifest = load_manifest(Path(args.manifest))
    else:
        manifest = build_manifest(load_matrix(Path(args.matrix)), Path(args.templates))

    strategy_ids = {item.strip() for item in args.strategy_id if item and item.strip()} or None
    plan = build_smoke_plan(
        manifest,
        base_url=args.base_url,
        mode=args.mode,
        start_date=args.start_date,
        end_date=args.end_date,
        initial_capital=args.initial_capital,
        commission_rate=args.commission_rate,
        tax_rate=args.tax_rate,
        slippage=args.slippage,
        strategy_ids=strategy_ids,
        broker=args.broker,
    )

    payload = execute_plan(
        plan,
        timeout_seconds=args.timeout_seconds,
        poll_interval_seconds=args.poll_interval_seconds,
    ) if args.execute else plan

    output = json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(output)
    else:
        Path(args.output).write_text(output + ("\n" if not output.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
