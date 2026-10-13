#!/usr/bin/env python3
"""Render a markdown dashboard for the intraday validation reports root."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _render_status(value: Any) -> str:
    # ``False or ""`` collapses to the empty string, so handle booleans before
    # normalizing string-valued statuses.
    if value is True:
        return "PASS"
    if value is False:
        return "FAIL"
    normalized = str(value or "").strip().lower()
    if normalized in {"passed", "true"}:
        return "PASS"
    if normalized in {"failed", "false"}:
        return "FAIL"
    if normalized == "partial":
        return "PARTIAL"
    if normalized == "planned":
        return "PLANNED"
    if normalized in {"", "none", "null"}:
        return "-"
    return str(value)


def collect_recent_report_indices(reports_root_dir: Path, limit: int = 12) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    for child in sorted(reports_root_dir.iterdir(), reverse=True):
        if not child.is_dir():
            continue
        report_index_path = child / "report_index.json"
        if not report_index_path.exists():
            continue
        payload = load_json(report_index_path)
        payload["report_name"] = child.name
        rows.append(payload)
        if len(rows) >= limit:
            break
    return rows


def build_markdown(
    *,
    reports_root_dir: Path,
    reports_root_index: dict[str, Any],
    recent_reports: list[dict[str, Any]],
) -> str:
    latest_report_entry = reports_root_index.get("latest_report") or "-"
    latest_executed_report_entry = reports_root_index.get("latest_executed_report") or "-"
    latest_report = (
        latest_report_entry.get("report_name")
        if isinstance(latest_report_entry, dict)
        else latest_report_entry
    )
    latest_executed_report = (
        latest_executed_report_entry.get("report_name")
        if isinstance(latest_executed_report_entry, dict)
        else latest_executed_report_entry
    )
    status_counts = (
        reports_root_index.get("overall_status_counts")
        or reports_root_index.get("status_counts")
        or {}
    )
    lines = [
        "# Intraday Validation Reports Dashboard",
        "",
        "- **Overview**: `validation/OVERVIEW.md`",
        "",
        "## Current Snapshot",
        f"- **Reports root**: `{reports_root_dir.resolve()}`",
        f"- **Latest report**: `{latest_report}`",
        f"- **Latest executed report**: `{latest_executed_report}`",
    ]

    if status_counts:
        lines.append("- **Status counts**:")
        for key in sorted(status_counts):
            lines.append(f"  - `{key}`: `{status_counts[key]}`")

    lines.extend(
        [
            "",
            "## Recent Reports",
            "",
            "| Report | Pipeline | Overall | Backtest | Watch-bot | Assertion | Baseline compare |",
            "| --- | --- | --- | --- | --- | --- | --- |",
        ]
    )
    if recent_reports:
        for row in recent_reports:
            lines.append(
                "| {report} | {pipeline} | {overall} | {backtest} | {watchbot} | {assertion} | {comparison} |".format(
                    report=row.get("report_name", "-"),
                    pipeline=_render_status(row.get("passed")),
                    overall=_render_status(row.get("overall_status")),
                    backtest=_render_status(row.get("backtest_status")),
                    watchbot=_render_status(row.get("watchbot_status")),
                    assertion=_render_status(row.get("assertion_passed")),
                    comparison=_render_status(row.get("comparison_passed")),
                )
            )
    else:
        lines.append("| - | - | - | - | - | - | - |")

    lines.extend(["", "## Latest Baseline Paths"])
    latest_row = recent_reports[0] if recent_reports else {}
    baseline = latest_row.get("baseline") or {}
    next_commands = latest_row.get("next_commands") or {}
    lines.append(f"- **Planned baseline**: `{baseline.get('planned_baseline_path') or '-'}`")
    lines.append(f"- **Promoted baseline**: `{baseline.get('promoted_baseline_path') or '-'}`")
    lines.append(f"- **Comparison artifact**: `{baseline.get('comparison_path') or '-'}`")

    latest_files = latest_row.get("files") or {}
    quick_commands = latest_row.get("quick_commands") or {}
    next_commands = latest_row.get("next_commands") or {}
    lines.extend(
        [
            "",
            "## Latest Report Quick Links",
            f"- **Latest report dir**: `{latest_row.get('report_dir') or '-'}`",
            f"- **Latest report markdown**: `{latest_files.get('report_markdown') or latest_files.get('report_md') or '-'}`",
            f"- **Latest pipeline json**: `{latest_files.get('pipeline') or '-'}`",
            "",
            "## Common Commands",
            "```bash",
            str(quick_commands.get("assert_report") or next_commands.get("assert") or "python apps/open-trading-api/backtester/validation/assert_intraday_validation_report.py --report /abs/path/to/report_dir --pretty"),
            "```",
            "```bash",
            str(quick_commands.get("build_promotion_manifest") or next_commands.get("promotion_manifest") or "python apps/open-trading-api/backtester/validation/build_intraday_validation_promotion_manifest.py --report-dir /abs/path/to/report_dir --baselines-dir apps/open-trading-api/backtester/validation/baselines --comparisons-dir apps/open-trading-api/backtester/validation/comparisons --pretty"),
            "```",
            "```bash",
            str(quick_commands.get("publish_and_promote") or next_commands.get("publish") or "python apps/open-trading-api/backtester/validation/publish_intraday_validation_artifacts.py --report-dir /abs/path/to/report_dir --baselines-dir apps/open-trading-api/backtester/validation/baselines --comparisons-dir apps/open-trading-api/backtester/validation/comparisons --promote-baseline --pretty"),
            "```",
        ]
    )

    lines.extend(["", "## Navigation"])
    if recent_reports:
        for row in recent_reports[:5]:
            files = row.get("files") or {}
            lines.append(f"- **{row.get('report_name', '-')}**")
            lines.append(f"  - `report_index.json`: `{files.get('report_index') or '-'}`")
            lines.append(f"  - `report.md`: `{files.get('report_markdown') or files.get('report_md') or '-'}`")
            lines.append(f"  - `pipeline.json`: `{files.get('pipeline') or '-'}`")
    else:
        lines.append("- 아직 report 산출물이 없습니다.")

    return "\n".join(lines) + "\n"


def write_reports_root_markdown(*, reports_root_dir: Path, reports_root_index: dict[str, Any]) -> Path:
    recent_reports = collect_recent_report_indices(reports_root_dir)
    output_path = reports_root_dir / "README.md"
    output_path.write_text(
        build_markdown(
            reports_root_dir=reports_root_dir,
            reports_root_index=reports_root_index,
            recent_reports=recent_reports,
        ),
        encoding="utf-8",
    )
    return output_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Render a markdown dashboard for the validation reports root")
    parser.add_argument("--reports-root", required=True, help="Path to validation/reports")
    parser.add_argument("--output", help="Optional markdown output path; defaults to <reports-root>/README.md")
    args = parser.parse_args()

    reports_root_dir = Path(args.reports_root).resolve()
    reports_root_index = load_json(reports_root_dir / "index.json")
    markdown = build_markdown(
        reports_root_dir=reports_root_dir,
        reports_root_index=reports_root_index,
        recent_reports=collect_recent_report_indices(reports_root_dir),
    )
    output_path = Path(args.output).resolve() if args.output else reports_root_dir / "README.md"
    output_path.write_text(markdown, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
