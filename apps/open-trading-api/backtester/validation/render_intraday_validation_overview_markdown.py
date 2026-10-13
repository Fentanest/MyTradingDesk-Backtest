#!/usr/bin/env python3
"""Render a top-level markdown overview for intraday validation assets."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.index_intraday_validation_baselines as baselines_index  # type: ignore
import validation.index_intraday_validation_reports as reports_index  # type: ignore
import validation.render_intraday_validation_comparisons_markdown as comparisons_dashboard  # type: ignore


def _status(value: Any) -> str:
    normalized = str(value or "").strip().lower()
    if normalized == "passed":
        return "PASS"
    if normalized == "failed":
        return "FAIL"
    if normalized == "partial":
        return "PARTIAL"
    if normalized == "planned":
        return "PLANNED"
    if normalized in {"", "missing"}:
        return "-"
    return str(value)


def build_markdown(
    *,
    validation_dir: Path,
    reports_root_index: dict[str, Any],
    baselines_index_payload: dict[str, Any],
    comparison_rows: list[dict[str, Any]],
) -> str:
    latest_report = reports_root_index.get("latest_report") or {}
    latest_executed_report = reports_root_index.get("latest_executed_report") or {}
    latest_baseline = baselines_index_payload.get("latest_baseline") or {}
    latest_comparison = comparison_rows[-1] if comparison_rows else {}
    quick_commands = latest_report.get("quick_commands") or {}
    report_status_counts = reports_root_index.get("status_counts") or {}
    baseline_status_counts = baselines_index_payload.get("status_counts") or {}
    comparison_passed_count = sum(1 for row in comparison_rows if row.get("passed"))
    comparison_failed_count = sum(1 for row in comparison_rows if not row.get("passed"))

    lines = [
        "# Intraday Validation Overview",
        "",
        "## Recommended Read Order",
        "- `validation/OVERVIEW.md` -> 전체 현재 상태 확인",
        "- `validation/reports/README.md` -> 최근 run 흐름 확인",
        f"- 최신 report markdown -> `{(Path(str(latest_report.get('report_dir') or validation_dir / 'reports')) / 'report.md') if latest_report else '-'}`",
        "- `validation/baselines/DASHBOARD.md` -> committed 기준선 확인",
        "- `validation/comparisons/DASHBOARD.md` -> baseline 대비 회귀 이력 확인",
        "",
        "## Current Snapshot",
        f"- **Validation dir**: `{validation_dir.resolve()}`",
        f"- **Latest report**: `{latest_report.get('report_name') or '-'}`",
        f"- **Latest executed report**: `{latest_executed_report.get('report_name') or '-'}`",
        f"- **Latest baseline**: `{latest_baseline.get('baseline_name') or '-'}`",
        f"- **Latest comparison**: `{latest_comparison.get('comparison_name') or '-'}`",
        "",
        "## Counts",
        f"- **Reports**: `{reports_root_index.get('total_reports', 0)}`",
        f"- **Baselines**: `{baselines_index_payload.get('total_baselines', 0)}`",
        f"- **Comparisons**: `{len(comparison_rows)}`",
        f"- **Passing comparisons**: `{comparison_passed_count}`",
        f"- **Failing comparisons**: `{comparison_failed_count}`",
    ]

    if report_status_counts:
        lines.append("- **Report status counts**:")
        for key in sorted(report_status_counts):
            lines.append(f"  - `{key}`: `{report_status_counts[key]}`")

    if baseline_status_counts:
        lines.append("- **Baseline status counts**:")
        for key in sorted(baseline_status_counts):
            lines.append(f"  - `{key}`: `{baseline_status_counts[key]}`")

    lines.extend(
        [
            "",
            "## Dashboards",
            "- **Reports root**: `validation/reports/README.md`",
            "- **Baselines**: `validation/baselines/DASHBOARD.md`",
            "- **Comparisons**: `validation/comparisons/DASHBOARD.md`",
            "",
            "## Quick Links",
            f"- **Latest report markdown**: `{(Path(str(latest_report.get('report_dir') or '-')) / 'report.md') if latest_report.get('report_dir') else '-'}`",
            "- **Reports root dashboard**: `validation/reports/README.md`",
            "- **Baselines dashboard**: `validation/baselines/DASHBOARD.md`",
            "- **Comparisons dashboard**: `validation/comparisons/DASHBOARD.md`",
            "",
            "## Common Commands",
            "```bash",
            "python apps/open-trading-api/backtester/validation/run_intraday_validation_pipeline.py \\",
            "  --start-date 2026-05-01 \\",
            "  --end-date 2026-05-31 \\",
            "  --pretty",
            "```",
            "```bash",
            str(quick_commands.get("check_against_reference_baseline") or (
                "python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py "
                f"--current {latest_report.get('report_dir') or '/abs/path/to/report_dir'} "
                f"--baseline {latest_baseline.get('baseline_path') or '/abs/path/to/baseline.json'} --pretty"
            )),
            "```",
            "```bash",
            str(quick_commands.get("publish_and_promote") or (
                "python apps/open-trading-api/backtester/validation/publish_intraday_validation_artifacts.py "
                f"--report-dir {latest_report.get('report_dir') or '/abs/path/to/report_dir'} "
                "--baselines-dir apps/open-trading-api/backtester/validation/baselines "
                "--comparisons-dir apps/open-trading-api/backtester/validation/comparisons --promote-baseline --pretty"
            )),
            "```",
            "",
            "## Latest Artifact Paths",
            f"- **Reports index**: `{validation_dir / 'reports' / 'index.json'}`",
            f"- **Latest baseline snapshot**: `{latest_baseline.get('baseline_path') or '-'}`",
            f"- **Latest comparison artifact**: `{latest_comparison.get('comparison_path') or '-'}`",
        ]
    )

    lines.extend(
        [
            "",
            "## Recent Top-Level Items",
            "",
            "| Kind | Name | Status | Detail |",
            "| --- | --- | --- | --- |",
            f"| Report | {latest_report.get('report_name') or '-'} | {_status(latest_report.get('overall_status'))} | latest report dir |",
            f"| Baseline | {latest_baseline.get('baseline_name') or '-'} | {_status(latest_baseline.get('overall_status'))} | latest committed baseline |",
            f"| Comparison | {latest_comparison.get('comparison_name') or '-'} | {'PASS' if latest_comparison.get('passed') else ('FAIL' if latest_comparison else '-')} | latest committed comparison |",
        ]
    )

    return "\n".join(lines) + "\n"


def write_overview_markdown(*, validation_dir: Path) -> Path:
    reports_root = validation_dir / "reports"
    baselines_dir = validation_dir / "baselines"
    comparisons_dir = validation_dir / "comparisons"
    output_path = validation_dir / "OVERVIEW.md"
    output_path.write_text(
        build_markdown(
            validation_dir=validation_dir,
            reports_root_index=reports_index.build_index(reports_root),
            baselines_index_payload=baselines_index.build_index(baselines_dir),
            comparison_rows=comparisons_dashboard.collect_comparisons(comparisons_dir),
        ),
        encoding="utf-8",
    )
    return output_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Render a top-level markdown overview for intraday validation assets")
    parser.add_argument("--validation-dir", required=True, help="Path to the validation directory")
    parser.add_argument("--output", help="Optional markdown output path; defaults to <validation-dir>/OVERVIEW.md")
    args = parser.parse_args()

    validation_dir = Path(args.validation_dir).resolve()
    markdown = build_markdown(
        validation_dir=validation_dir,
        reports_root_index=reports_index.build_index(validation_dir / "reports"),
        baselines_index_payload=baselines_index.build_index(validation_dir / "baselines"),
        comparison_rows=comparisons_dashboard.collect_comparisons(validation_dir / "comparisons"),
    )
    output_path = Path(args.output).resolve() if args.output else validation_dir / "OVERVIEW.md"
    output_path.write_text(markdown, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
