#!/usr/bin/env python3
"""Index intraday validation suite reports into a compact history artifact."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import collect_strategy_ids, count_statuses, load_json, write_json_cli


def summarize_report_dir(report_dir: Path) -> dict[str, Any] | None:
    summary_path = report_dir / "summary.json"
    if not summary_path.exists():
        return None

    summary = load_json(summary_path)
    manifest = load_json(report_dir / "manifest.json") if (report_dir / "manifest.json").exists() else {}
    report_index = load_json(report_dir / "report_index.json") if (report_dir / "report_index.json").exists() else {}
    generated_at = str(summary.get("generated_at") or "")
    backtest = summary.get("backtest") or {}
    watchbot = summary.get("watchbot") or {}

    return {
        "report_name": report_dir.name,
        "report_dir": str(report_dir.resolve()),
        "generated_at": generated_at,
        "overall_status": str(summary.get("overall_status") or "missing"),
        "backtest_status": str(backtest.get("overall_status") or "missing"),
        "watchbot_status": str(watchbot.get("overall_status") or "missing"),
        "backtest_total": int(backtest.get("total") or 0),
        "watchbot_total": int(watchbot.get("total") or 0),
        "backtest_mode": str(backtest.get("mode") or "missing"),
        "watchbot_mode": str(watchbot.get("mode") or "missing"),
        "strategy_ids": collect_strategy_ids(manifest),
        "has_manifest": bool(manifest),
        "files": dict(report_index.get("files") or {}),
        "baseline": dict(report_index.get("baseline") or {}),
        "next_commands": dict(report_index.get("next_commands") or {}),
        "quick_commands": dict(report_index.get("quick_commands") or {}),
    }


def build_index(reports_dir: Path) -> dict[str, Any]:
    entries = [
        entry
        for report_dir in sorted(
            (path for path in reports_dir.iterdir() if path.is_dir()),
            key=lambda path: path.name,
        )
        if (entry := summarize_report_dir(report_dir)) is not None
    ] if reports_dir.exists() else []

    latest_report = entries[-1] if entries else None
    latest_executed_report = next(
        (
            entry
            for entry in reversed(entries)
            if entry["backtest_mode"] == "executed" or entry["watchbot_mode"] == "executed"
        ),
        None,
    )

    return {
        "reports_dir": str(reports_dir.resolve()),
        "total_reports": len(entries),
        "status_counts": count_statuses(entries),
        "latest_report": latest_report,
        "latest_executed_report": latest_executed_report,
        "reports": entries,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Index intraday validation suite reports")
    parser.add_argument("--reports-dir", required=True, help="Directory containing validation suite report directories")
    parser.add_argument("--output", default="-", help="Output path for index JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    write_json_cli(
        build_index(Path(args.reports_dir)),
        output=args.output,
        pretty=args.pretty,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
