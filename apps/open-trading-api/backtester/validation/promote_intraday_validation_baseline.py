#!/usr/bin/env python3
"""Promote an executed intraday validation report into a committed baseline snapshot."""

from __future__ import annotations

import argparse
import json
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def resolve_summary_path(report_dir: Path) -> Path:
    return report_dir / "summary.json"


def resolve_manifest_path(report_dir: Path) -> Path:
    return report_dir / "manifest.json"


def collect_strategy_ids(manifest: dict[str, Any]) -> list[str]:
    seen: set[str] = set()
    out: list[str] = []
    for key in ("backtest_smoke_runs", "watchbot_invariant_runs"):
        for run in manifest.get(key, []):
            strategy_id = str(run.get("strategy_id") or "").strip()
            if strategy_id and strategy_id not in seen:
                seen.add(strategy_id)
                out.append(strategy_id)
    return out


def build_baseline_snapshot(report_dir: Path, summary: dict[str, Any], manifest: dict[str, Any]) -> dict[str, Any]:
    return {
        "baseline_name": report_dir.name,
        "report_dir": str(report_dir.resolve()),
        "promoted_at": datetime.now(timezone.utc).isoformat(),
        "overall_status": str(summary.get("overall_status") or "missing"),
        "strategy_ids": collect_strategy_ids(manifest),
        "summary": summary,
        "manifest": manifest,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Promote an intraday validation suite report to baseline snapshot")
    parser.add_argument("--report-dir", required=True, help="Validation suite report directory containing manifest.json and summary.json")
    parser.add_argument("--output", required=True, help="Output path for baseline snapshot JSON")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    report_dir = Path(args.report_dir)
    summary = load_json(resolve_summary_path(report_dir))
    manifest = load_json(resolve_manifest_path(report_dir))
    snapshot = build_baseline_snapshot(report_dir, summary, manifest)

    payload = json.dumps(snapshot, ensure_ascii=False, indent=2 if args.pretty else None)
    Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
