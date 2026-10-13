#!/usr/bin/env python3
"""Publish validation artifacts using canonical report/baseline/comparison naming."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.check_intraday_validation_against_baseline as baseline_check  # type: ignore
import validation.index_intraday_validation_baselines as baseline_index  # type: ignore
import validation.promote_intraday_validation_baseline as baseline_promoter  # type: ignore


def canonical_report_name(report_path: Path) -> str:
    if report_path.is_dir():
        return report_path.name
    if report_path.name == "summary.json" and report_path.parent.name:
        return report_path.parent.name
    return report_path.stem


def canonical_baseline_path(baselines_dir: Path, report_name: str) -> Path:
    return baselines_dir / f"{report_name}.json"


def canonical_comparison_path(comparisons_dir: Path, current_report_name: str, baseline_name: str) -> Path:
    return comparisons_dir / f"{current_report_name}__vs__{baseline_name}.json"


def resolve_existing_baseline(baselines_dir: Path, explicit_baseline: Path | None) -> Path | None:
    if explicit_baseline:
        return explicit_baseline
    index = baseline_index.build_index(baselines_dir)
    latest = index.get("latest_baseline")
    if latest and latest.get("baseline_path"):
        return Path(str(latest["baseline_path"]))
    return None


def write_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def publish_artifacts(
    *,
    report_dir: Path,
    baselines_dir: Path,
    comparisons_dir: Path,
    baseline: Path | None,
    promote_baseline: bool,
) -> dict[str, Any]:
    report_name = canonical_report_name(report_dir)
    promotion_target_path = canonical_baseline_path(baselines_dir, report_name)
    comparison_baseline_path = resolve_existing_baseline(baselines_dir, baseline)

    promoted_baseline_path: str | None = None
    if promote_baseline:
        summary = baseline_promoter.load_json(baseline_promoter.resolve_summary_path(report_dir))
        manifest = baseline_promoter.load_json(baseline_promoter.resolve_manifest_path(report_dir))
        snapshot = baseline_promoter.build_baseline_snapshot(report_dir, summary, manifest)
        write_json(promotion_target_path, snapshot)
        promoted_baseline_path = str(promotion_target_path.resolve())

    comparison_payload: dict[str, Any] | None = None
    comparison_path: str | None = None
    if comparison_baseline_path and comparison_baseline_path.exists():
        baseline_name = comparison_baseline_path.stem
        comparison_target = canonical_comparison_path(comparisons_dir, report_name, baseline_name)
        comparison_payload = baseline_check.build_check_result(
            baseline_path=comparison_baseline_path,
            current_path=report_dir,
        )
        write_json(comparison_target, comparison_payload)
        comparison_path = str(comparison_target.resolve())

    return {
        "report_name": report_name,
        "report_dir": str(report_dir.resolve()),
        "planned_baseline_path": str(promotion_target_path.resolve()),
        "comparison_baseline_path": str(comparison_baseline_path.resolve()) if comparison_baseline_path else None,
        "promoted_baseline_path": promoted_baseline_path,
        "comparison_path": comparison_path,
        "comparison": comparison_payload,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Publish validation artifacts with canonical naming")
    parser.add_argument("--report-dir", required=True, help="Validation suite report directory")
    parser.add_argument("--baselines-dir", required=True, help="Committed baselines directory")
    parser.add_argument("--comparisons-dir", required=True, help="Comparison artifacts directory")
    parser.add_argument("--baseline", help="Optional explicit baseline snapshot path")
    parser.add_argument("--promote-baseline", action="store_true", help="Promote the current report as a baseline snapshot")
    parser.add_argument("--output", default="-", help="Output path for publish JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    payload = publish_artifacts(
        report_dir=Path(args.report_dir),
        baselines_dir=Path(args.baselines_dir),
        comparisons_dir=Path(args.comparisons_dir),
        baseline=Path(args.baseline) if args.baseline else None,
        promote_baseline=args.promote_baseline,
    )
    text = json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(text)
    else:
        Path(args.output).write_text(text + ("\n" if not text.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
