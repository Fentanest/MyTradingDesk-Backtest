#!/usr/bin/env python3
"""Render a markdown dashboard for committed intraday validation comparisons."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import load_json, run_dashboard_markdown_cli, write_dashboard_markdown


def summarize_comparison(path: Path) -> dict[str, Any] | None:
    if path.suffix.lower() != ".json":
        return None
    payload = load_json(path)
    comparison = payload.get("comparison") or {}
    regressions = list(comparison.get("regressions") or [])
    return {
        "comparison_name": path.stem,
        "comparison_path": str(path.resolve()),
        "baseline_path": str(payload.get("baseline_path") or ""),
        "current_path": str(payload.get("current_path") or ""),
        "passed": bool(payload.get("passed")),
        "regression_count": len(regressions),
        "overall_regressed": bool(comparison.get("overall_regressed")),
    }


def collect_comparisons(comparisons_dir: Path) -> list[dict[str, Any]]:
    rows = []
    if comparisons_dir.exists():
        for path in sorted(comparisons_dir.glob("*.json")):
            entry = summarize_comparison(path)
            if entry is not None:
                rows.append(entry)
    return rows


def build_markdown(*, comparisons_dir: Path, rows: list[dict[str, Any]]) -> str:
    latest = rows[-1] if rows else {}
    passed_count = sum(1 for row in rows if row.get("passed"))
    failed_count = sum(1 for row in rows if not row.get("passed"))

    lines = [
        "# Intraday Validation Comparisons Dashboard",
        "",
        "- **Overview**: `validation/OVERVIEW.md`",
        "",
        "## Current Snapshot",
        f"- **Comparisons dir**: `{comparisons_dir.resolve()}`",
        f"- **Total comparisons**: `{len(rows)}`",
        f"- **Passed**: `{passed_count}`",
        f"- **Failed**: `{failed_count}`",
        f"- **Latest comparison**: `{latest.get('comparison_name') or '-'}`",
        "",
        "## Recent Comparisons",
        "",
        "| Comparison | Passed | Regression count | Overall regressed | Baseline | Current |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    if rows:
        for row in reversed(rows[-12:]):
            lines.append(
                "| {name} | {passed} | {regression_count} | {overall_regressed} | {baseline} | {current} |".format(
                    name=row.get("comparison_name") or "-",
                    passed="PASS" if row.get("passed") else "FAIL",
                    regression_count=row.get("regression_count", 0),
                    overall_regressed="YES" if row.get("overall_regressed") else "NO",
                    baseline=row.get("baseline_path") or "-",
                    current=row.get("current_path") or "-",
                )
            )
    else:
        lines.append("| - | - | - | - | - | - |")

    if latest:
        lines.extend(
            [
                "",
                "## Latest Comparison Artifact",
                f"- **Artifact path**: `{latest.get('comparison_path') or '-'}`",
                f"- **Baseline path**: `{latest.get('baseline_path') or '-'}`",
                f"- **Current path**: `{latest.get('current_path') or '-'}`",
            ]
        )

    latest_baseline_path = latest.get("baseline_path") or "/abs/path/to/baseline.json"
    latest_current_path = latest.get("current_path") or "/abs/path/to/report_dir"
    lines.extend(
        [
            "",
            "## Common Commands",
            "```bash",
            f"python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py --current {latest_current_path} --baseline {latest_baseline_path} --pretty",
            "```",
            "```bash",
            f"python apps/open-trading-api/backtester/validation/compare_intraday_validation_reports.py --baseline {latest_baseline_path} --current {latest_current_path} --pretty",
            "```",
        ]
    )

    return "\n".join(lines) + "\n"


def _render_comparisons(directory: Path) -> str:
    return build_markdown(comparisons_dir=directory, rows=collect_comparisons(directory))


def write_comparisons_markdown(*, comparisons_dir: Path) -> Path:
    return write_dashboard_markdown(comparisons_dir / "DASHBOARD.md", _render_comparisons(comparisons_dir))


def main(argv: list[str] | None = None) -> int:
    desc = "Render a markdown dashboard for committed comparison artifacts"
    return run_dashboard_markdown_cli(flag="--comparisons-dir", description=desc, renderer=_render_comparisons, argv=argv)


if __name__ == "__main__":
    raise SystemExit(main())
