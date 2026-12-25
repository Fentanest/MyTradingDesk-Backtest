#!/usr/bin/env python3
"""Assert whether an intraday validation suite report meets the required gate."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import load_json as load_summary
from _common import resolve_summary_argument


def resolve_summary_path(*, summary_path: str | None, report_dir: str | None) -> Path:
    return resolve_summary_argument(summary_path=summary_path, report_dir=report_dir)


def build_assertion(
    summary: dict[str, Any],
    *,
    allow_partial: bool,
    allow_planned: bool,
    require_backtest: bool,
) -> dict[str, Any]:
    issues: list[str] = []
    overall_status = str(summary.get("overall_status") or "missing").strip().lower()
    allowed_statuses = {"passed"}
    if allow_partial:
        allowed_statuses.add("partial")
    if allow_planned:
        allowed_statuses.add("planned")

    if overall_status not in allowed_statuses:
        issues.append(f"overall_status={overall_status or 'missing'}")

    backtest = summary.get("backtest") or {}
    backtest_total = int(backtest.get("total") or 0)

    if require_backtest and backtest_total == 0:
        issues.append("backtest runs missing")

    if require_backtest and str(backtest.get("overall_status") or "missing").strip().lower() == "missing":
        issues.append("backtest summary missing")

    return {
        "passed": not issues,
        "overall_status": overall_status,
        "allowed_statuses": sorted(allowed_statuses),
        "issues": issues,
        "backtest_status": str(backtest.get("overall_status") or "missing").strip().lower(),
        "backtest_total": backtest_total,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Assert an intraday validation suite summary")
    parser.add_argument("--summary", help="Path to summary.json")
    parser.add_argument("--report-dir", help="Path to a validation suite report directory")
    parser.add_argument("--allow-partial", action="store_true", help="Treat partial results as passing")
    parser.add_argument("--allow-planned", action="store_true", help="Treat planned-only results as passing")
    parser.add_argument("--skip-backtest", action="store_true", help="Do not require backtest coverage")
    parser.add_argument("--output", default="-", help="Output path for assertion JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    summary_path = resolve_summary_path(summary_path=args.summary, report_dir=args.report_dir)
    assertion = build_assertion(
        load_summary(summary_path),
        allow_partial=args.allow_partial,
        allow_planned=args.allow_planned,
        require_backtest=not args.skip_backtest,
    )

    payload = json.dumps(assertion, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(payload)
    else:
        Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")

    return 0 if assertion["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
