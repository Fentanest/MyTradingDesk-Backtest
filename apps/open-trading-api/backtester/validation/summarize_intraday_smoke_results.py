#!/usr/bin/env python3
"""Summarize intraday smoke runner outputs into a single pass/fail report.

This script accepts the JSON output of:
- run_intraday_smoke_manifest.py

It normalizes dry-run plans and executed results into one report so Phase 5
validation can accumulate human-readable evidence instead of scattered raw JSON.
"""

from __future__ import annotations

import argparse
import json
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import load_json


def has_key(payload: dict[str, Any], key: str) -> bool:
    return isinstance(payload, dict) and key in payload


def summarize_backtest_payload(payload: dict[str, Any]) -> dict[str, Any]:
    if has_key(payload, "executed_runs"):
        runs = []
        passed = failed = 0
        for run in payload.get("executed_runs", []):
            state = str(run.get("state") or "").strip().lower()
            issues: list[str] = []
            if state != "completed":
                issues.append(f"state={state or 'unknown'}")
            if state == "completed" and run.get("result") is None:
                issues.append("completed result missing")
            status = "passed" if not issues else "failed"
            if status == "passed":
                passed += 1
            else:
                failed += 1
            runs.append(
                {
                    "strategy_id": run.get("strategy_id"),
                    "job_id": run.get("job_id"),
                    "status": status,
                    "issues": issues,
                }
            )
        overall = "passed" if failed == 0 else "failed"
        return {
            "kind": "backtest",
            "mode": "executed",
            "total": len(runs),
            "passed": passed,
            "failed": failed,
            "runs": runs,
            "overall_status": overall,
        }

    if has_key(payload, "backtest_smoke_runs"):
        runs = [
            {
                "strategy_id": run.get("strategy_id"),
                "signal_timeframe": run.get("signal_timeframe"),
                "status": "planned",
                "issues": [],
            }
            for run in payload.get("backtest_smoke_runs", [])
        ]
        return {
            "kind": "backtest",
            "mode": "planned",
            "total": len(runs),
            "passed": 0,
            "failed": 0,
            "runs": runs,
            "overall_status": "planned",
        }

    return {
        "kind": "backtest",
        "mode": "missing",
        "total": 0,
        "passed": 0,
        "failed": 0,
        "runs": [],
        "overall_status": "missing",
    }






def build_summary(
    *,
    backtest_payload: dict[str, Any] | None,
) -> dict[str, Any]:
    backtest = summarize_backtest_payload(backtest_payload or {})
    return {
        "generated_at": datetime.now(UTC).isoformat(),
        "backtest": backtest,
        "overall_status": backtest["overall_status"],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Summarize intraday smoke runner outputs")
    parser.add_argument("--backtest-result", help="Path to run_intraday_smoke_manifest output JSON")
    parser.add_argument("--output", default="-", help="Output path for summary JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    summary = build_summary(
        backtest_payload=load_json(Path(args.backtest_result)) if args.backtest_result else None,
    )
    payload = json.dumps(summary, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(payload)
    else:
        Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
