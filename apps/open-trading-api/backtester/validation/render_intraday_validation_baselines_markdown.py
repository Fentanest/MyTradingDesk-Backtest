#!/usr/bin/env python3
"""Render a markdown dashboard for committed intraday validation baselines."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.index_intraday_validation_baselines as baselines_index  # type: ignore
from validation._common import (  # type: ignore
    render_status,
    run_dashboard_markdown_cli,
    write_dashboard_markdown,
)


def build_markdown(*, baselines_dir: Path, index_payload: dict[str, Any]) -> str:
    latest = index_payload.get("latest_baseline") or {}
    status_counts = index_payload.get("status_counts") or {}
    baselines = list(index_payload.get("baselines") or [])

    lines = [
        "# Intraday Validation Baselines Dashboard",
        "",
        "- **Overview**: `validation/OVERVIEW.md`",
        "",
        "## Current Snapshot",
        f"- **Baselines dir**: `{baselines_dir.resolve()}`",
        f"- **Total baselines**: `{index_payload.get('total_baselines', 0)}`",
        f"- **Latest baseline**: `{latest.get('baseline_name') or '-'}`",
        f"- **Latest baseline status**: `{render_status(latest.get('overall_status'))}`",
        f"- **Latest report dir**: `{latest.get('report_dir') or '-'}`",
    ]
    if status_counts:
        lines.append("- **Status counts**:")
        for key in sorted(status_counts):
            lines.append(f"  - `{key}`: `{status_counts[key]}`")

    lines.extend(
        [
            "",
            "## Recent Baselines",
            "",
            "| Baseline | Status | Promoted at | Strategy count | Report dir |",
            "| --- | --- | --- | --- | --- |",
        ]
    )
    if baselines:
        for entry in reversed(baselines[-12:]):
            lines.append(
                "| {name} | {status} | {promoted_at} | {strategy_count} | {report_dir} |".format(
                    name=entry.get("baseline_name") or "-",
                    status=render_status(entry.get("overall_status")),
                    promoted_at=entry.get("promoted_at") or "-",
                    strategy_count=len(entry.get("strategy_ids") or []),
                    report_dir=entry.get("report_dir") or "-",
                )
            )
    else:
        lines.append("| - | - | - | - | - |")

    if latest:
        lines.extend(
            [
                "",
                "## Latest Baseline Artifact",
                f"- **Snapshot path**: `{latest.get('baseline_path') or '-'}`",
                f"- **Source report dir**: `{latest.get('report_dir') or '-'}`",
            ]
        )

    latest_baseline_path = latest.get("baseline_path") or "/abs/path/to/baseline.json"
    lines.extend(
        [
            "",
            "## Common Commands",
            "```bash",
            "python apps/open-trading-api/backtester/validation/index_intraday_validation_baselines.py \\",
            "  --baselines-dir apps/open-trading-api/backtester/validation/baselines \\",
            "  --pretty",
            "```",
            "```bash",
            f"python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py --current /abs/path/to/report_dir --baseline {latest_baseline_path} --pretty",
            "```",
            "```bash",
            "python apps/open-trading-api/backtester/validation/promote_intraday_validation_baseline.py \\",
            "  --report-dir /abs/path/to/report_dir \\",
            "  --baselines-dir apps/open-trading-api/backtester/validation/baselines \\",
            "  --pretty",
            "```",
        ]
    )

    return "\n".join(lines) + "\n"


def _render_baselines(directory: Path) -> str:
    return build_markdown(baselines_dir=directory, index_payload=baselines_index.build_index(directory))


def write_baselines_markdown(*, baselines_dir: Path) -> Path:
    return write_dashboard_markdown(baselines_dir / "DASHBOARD.md", _render_baselines(baselines_dir))


def main(argv: list[str] | None = None) -> int:
    desc = "Render a markdown dashboard for committed validation baselines"
    return run_dashboard_markdown_cli(flag="--baselines-dir", description=desc, renderer=_render_baselines, argv=argv)


if __name__ == "__main__":
    raise SystemExit(main())
