#!/usr/bin/env python3
"""Build an operations manifest for promoting an executed validation report."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.promote_intraday_validation_baseline as baseline_promoter  # type: ignore
import validation.publish_intraday_validation_artifacts as publisher  # type: ignore


def shell_join(parts: list[str]) -> str:
    return " ".join(json.dumps(part, ensure_ascii=False) for part in parts)


def build_operation_commands(
    *,
    report_dir: Path,
    baselines_dir: Path,
    comparisons_dir: Path,
    baseline: Path | None,
) -> dict[str, str]:
    validation_dir = BACKTESTER_ROOT / "validation"
    assert_script = validation_dir / "assert_intraday_validation_report.py"
    compare_script = validation_dir / "check_intraday_validation_against_baseline.py"
    publish_script = validation_dir / "publish_intraday_validation_artifacts.py"

    commands = {
        "assert_report": shell_join(
            [
                "python",
                str(assert_script),
                "--report",
                str(report_dir),
                "--pretty",
            ]
        ),
        "publish_artifacts": shell_join(
            [
                "python",
                str(publish_script),
                "--report-dir",
                str(report_dir),
                "--baselines-dir",
                str(baselines_dir),
                "--comparisons-dir",
                str(comparisons_dir),
                "--promote-baseline",
                "--pretty",
            ]
        ),
    }
    if baseline:
        commands["compare_against_baseline"] = shell_join(
            [
                "python",
                str(compare_script),
                "--current",
                str(report_dir),
                "--baseline",
                str(baseline),
                "--pretty",
            ]
        )
    else:
        commands["compare_against_baseline"] = shell_join(
            [
                "python",
                str(compare_script),
                "--current",
                str(report_dir),
                "--baselines-dir",
                str(baselines_dir),
                "--pretty",
            ]
        )
    return commands


def build_promotion_manifest(
    *,
    report_dir: Path,
    baselines_dir: Path,
    comparisons_dir: Path,
    baseline: Path | None,
) -> dict[str, Any]:
    report_name = publisher.canonical_report_name(report_dir)
    summary_path = baseline_promoter.resolve_summary_path(report_dir)
    manifest_path = baseline_promoter.resolve_manifest_path(report_dir)
    comparison_baseline_path = publisher.resolve_existing_baseline(baselines_dir, baseline)
    planned_baseline_path = publisher.canonical_baseline_path(baselines_dir, report_name)
    planned_comparison_path = None
    if comparison_baseline_path:
        planned_comparison_path = publisher.canonical_comparison_path(
            comparisons_dir,
            report_name,
            comparison_baseline_path.stem,
        )

    return {
        "report_name": report_name,
        "report_dir": str(report_dir.resolve()),
        "summary_path": str(summary_path.resolve()),
        "summary_exists": summary_path.exists(),
        "manifest_path": str(manifest_path.resolve()),
        "manifest_exists": manifest_path.exists(),
        "planned_baseline_path": str(planned_baseline_path.resolve()),
        "comparison_baseline_path": str(comparison_baseline_path.resolve()) if comparison_baseline_path else None,
        "planned_comparison_path": str(planned_comparison_path.resolve()) if planned_comparison_path else None,
        "commands": build_operation_commands(
            report_dir=report_dir,
            baselines_dir=baselines_dir,
            comparisons_dir=comparisons_dir,
            baseline=comparison_baseline_path,
        ),
        "checklist": [
            {
                "id": "assert-report",
                "title": "summary.json assertion gate 통과 확인",
                "required": True,
            },
            {
                "id": "publish-artifacts",
                "title": "baseline snapshot과 comparison artifact publish",
                "required": True,
            },
            {
                "id": "compare-against-baseline",
                "title": "현재 executed report를 기준 baseline과 비교",
                "required": comparison_baseline_path is not None,
            },
            {
                "id": "stop-temp-containers",
                "title": "smoke 용 Docker/임시 컨테이너 종료",
                "required": False,
            },
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Build a promotion manifest for an executed validation report")
    parser.add_argument("--report-dir", required=True, help="Executed validation suite report directory")
    parser.add_argument("--baselines-dir", required=True, help="Committed baselines directory")
    parser.add_argument("--comparisons-dir", required=True, help="Committed comparisons directory")
    parser.add_argument("--baseline", help="Optional explicit baseline snapshot path")
    parser.add_argument("--output", default="-", help="Output path for manifest JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    payload = build_promotion_manifest(
        report_dir=Path(args.report_dir),
        baselines_dir=Path(args.baselines_dir),
        comparisons_dir=Path(args.comparisons_dir),
        baseline=Path(args.baseline) if args.baseline else None,
    )
    text = json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(text)
    else:
        Path(args.output).write_text(text + ("\n" if not text.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
