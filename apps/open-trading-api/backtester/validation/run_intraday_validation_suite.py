#!/usr/bin/env python3
"""Run the full intraday validation suite and persist all artifacts.

This script ties together the Phase 5 assets:
- validation matrix
- execution manifest
- backtest smoke runner
- summary normalizer

Default behavior is dry-run planning. Use `--execute` to actually hit the
backtest endpoint, then persist all raw outputs and the
combined summary under one report directory.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

from validation.build_intraday_execution_manifest import (  # type: ignore
    DEFAULT_MATRIX_PATH,
    DEFAULT_TEMPLATES_DIR,
    build_manifest,
    load_matrix,
)
import validation.run_intraday_smoke_manifest as backtest_runner  # type: ignore
import validation.summarize_intraday_smoke_results as summary_runner  # type: ignore


DEFAULT_BASE_URL = f"http://127.0.0.1:{os.environ.get('API_GATEWAY_PORT', '3097')}"
DEFAULT_REPORTS_DIR = BACKTESTER_ROOT / "validation" / "reports"


def utc_stamp() -> str:
    return datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")


def ensure_dir(path: Path) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    return path


def write_json(path: Path, payload: dict[str, Any]) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def run_suite(
    *,
    matrix_path: Path,
    templates_dir: Path,
    reports_dir: Path,
    report_name: str | None,
    base_url: str,
    mode: str,
    start_date: str,
    end_date: str,
    initial_capital: float,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
    broker: str | None = None,
    timeout_seconds: float,
    poll_interval_seconds: float,
    execute: bool,
    strategy_ids: set[str] | None,
) -> dict[str, Any]:
    manifest = build_manifest(load_matrix(matrix_path), templates_dir)

    report_dir = ensure_dir(reports_dir / (report_name or utc_stamp()))
    manifest_path = report_dir / "manifest.json"
    backtest_path = report_dir / "backtest.json"
    summary_path = report_dir / "summary.json"

    write_json(manifest_path, manifest)

    backtest_plan = backtest_runner.build_smoke_plan(
        manifest,
        base_url=base_url,
        mode=mode,
        start_date=start_date,
        end_date=end_date,
        initial_capital=initial_capital,
        commission_rate=commission_rate,
        tax_rate=tax_rate,
        slippage=slippage,
        broker=broker,
        strategy_ids=strategy_ids,
    )
    backtest_payload = (
        backtest_runner.execute_plan(
            backtest_plan,
            timeout_seconds=timeout_seconds,
            poll_interval_seconds=poll_interval_seconds,
        )
        if execute
        else backtest_plan
    )
    write_json(backtest_path, backtest_payload)

    summary_payload = summary_runner.build_summary(
        backtest_payload=backtest_payload,
    )
    write_json(summary_path, summary_payload)

    return {
        "report_dir": str(report_dir.resolve()),
        "manifest_path": str(manifest_path.resolve()),
        "backtest_path": str(backtest_path.resolve()),
        "summary_path": str(summary_path.resolve()),
        "summary": summary_payload,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Run the intraday validation suite and persist artifacts")
    parser.add_argument("--matrix", default=str(DEFAULT_MATRIX_PATH), help="Path to the intraday preset matrix JSON")
    parser.add_argument("--templates", default=str(DEFAULT_TEMPLATES_DIR), help="Path to the preset templates directory")
    parser.add_argument("--reports-dir", default=str(DEFAULT_REPORTS_DIR), help="Directory where suite reports should be stored")
    parser.add_argument("--report-name", help="Optional report directory name; defaults to a UTC timestamp")
    parser.add_argument("--base-url", default=DEFAULT_BASE_URL, help="Base URL of the API gateway")
    parser.add_argument("--mode", default="prod", help="Trading mode query/body value")
    parser.add_argument("--start-date", required=True, help="Backtest smoke start date (YYYY-MM-DD)")
    parser.add_argument("--end-date", required=True, help="Backtest smoke end date (YYYY-MM-DD)")
    parser.add_argument("--initial-capital", type=float, default=100_000_000, help="Backtest smoke initial capital")
    parser.add_argument("--commission-rate", type=float, default=None, help="Backtest smoke commission rate (omit = official basic rate table)")
    parser.add_argument("--tax-rate", type=float, default=None, help="Backtest smoke sell tax rate (omit = per-instrument basic rate)")
    parser.add_argument("--slippage", type=float, default=None, help="Backtest smoke slippage (omit = 0)")
    parser.add_argument("--broker", default=None, help="Broker id for commission defaults (kiwoom/toss/ls/kis_bankis/kis_branch)")
    parser.add_argument("--timeout-seconds", type=float, default=30.0, help="HTTP timeout")
    parser.add_argument("--poll-interval-seconds", type=float, default=2.0, help="Backtest status polling interval")
    parser.add_argument("--strategy-id", action="append", default=[], help="Limit to specific strategy_id (repeatable)")
    parser.add_argument("--execute", action="store_true", help="Actually run backtest smoke instead of dry-run planning")
    parser.add_argument("--output", default="-", help="Output path for the suite result JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    payload = run_suite(
        matrix_path=Path(args.matrix),
        templates_dir=Path(args.templates),
        reports_dir=Path(args.reports_dir),
        report_name=args.report_name,
        base_url=args.base_url,
        mode=args.mode,
        start_date=args.start_date,
        end_date=args.end_date,
        initial_capital=args.initial_capital,
        commission_rate=args.commission_rate,
        tax_rate=args.tax_rate,
        slippage=args.slippage,
        broker=args.broker,
        timeout_seconds=args.timeout_seconds,
        poll_interval_seconds=args.poll_interval_seconds,
        execute=args.execute,
        strategy_ids={item.strip() for item in args.strategy_id if item and item.strip()} or None,
    )

    output = json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(output)
    else:
        Path(args.output).write_text(output + ("\n" if not output.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
