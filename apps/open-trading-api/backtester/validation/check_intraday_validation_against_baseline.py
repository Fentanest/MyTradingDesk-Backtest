#!/usr/bin/env python3
"""Compare a current validation report against a committed baseline snapshot."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.compare_intraday_validation_reports as compare_runner  # type: ignore
import validation.index_intraday_validation_baselines as baseline_index  # type: ignore


def resolve_baseline_path(*, baseline: str | None, baselines_dir: str | None) -> Path:
    if baseline:
        return Path(baseline)
    if baselines_dir:
        index = baseline_index.build_index(Path(baselines_dir))
        latest = index.get("latest_baseline")
        if latest and latest.get("baseline_path"):
            return Path(str(latest["baseline_path"]))
    raise ValueError("baseline or baselines_dir is required")


def build_check_result(*, baseline_path: Path, current_path: Path) -> dict[str, Any]:
    comparison = compare_runner.compare_summaries(
        compare_runner.load_summary_payload(baseline_path),
        compare_runner.load_summary_payload(current_path),
    )
    return {
        "baseline_path": str(baseline_path.resolve()),
        "current_path": str(current_path.resolve()),
        "comparison": comparison,
        "passed": not comparison["has_regressions"],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Check a validation report against the latest or specified baseline")
    parser.add_argument("--current", required=True, help="Current summary.json or validation suite report directory")
    parser.add_argument("--baseline", help="Baseline snapshot JSON path")
    parser.add_argument("--baselines-dir", help="Directory containing committed baseline snapshot JSON files")
    parser.add_argument("--output", default="-", help="Output path for comparison JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    result = build_check_result(
        baseline_path=resolve_baseline_path(baseline=args.baseline, baselines_dir=args.baselines_dir),
        current_path=Path(args.current),
    )
    payload = json.dumps(result, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(payload)
    else:
        Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
