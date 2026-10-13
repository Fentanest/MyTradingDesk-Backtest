#!/usr/bin/env python3
"""Render a human-readable markdown summary for an intraday validation report."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _status_emoji(value: Any) -> str:
    # Preserve a failed boolean gate; ``False or ""`` would otherwise render it
    # as UNKNOWN in the human-readable report.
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
    return "UNKNOWN"


def _render_key_values(items: list[tuple[str, Any]]) -> list[str]:
    lines: list[str] = []
    for key, value in items:
        lines.append(f"- **{key}**: `{value}`")
    return lines


def build_markdown(
    *,
    report_dir: Path,
    suite: dict[str, Any],
    assertion: dict[str, Any],
    publish: dict[str, Any],
    promotion_manifest: dict[str, Any],
    report_index: dict[str, Any],
    reports_root_index: dict[str, Any],
    pipeline: dict[str, Any],
) -> str:
    summary = suite.get("summary") or {}
    backtest = summary.get("backtest") or {}
    watchbot = summary.get("watchbot") or {}
    comparison = publish.get("comparison") or {}
    commands = promotion_manifest.get("commands") or {}
    checklist = promotion_manifest.get("checklist") or []
    files = report_index.get("files") or {}

    lines = [
        f"# Intraday Validation Report: {report_dir.name}",
        "",
        "## Overall",
        f"- **Pipeline**: `{_status_emoji(pipeline.get('passed'))}`",
        f"- **Summary status**: `{summary.get('overall_status', 'missing')}`",
        f"- **Assertion gate**: `{_status_emoji(assertion.get('passed'))}`",
        f"- **Baseline comparison**: `{_status_emoji(comparison.get('passed')) if comparison else 'NOT_RUN'}`",
        f"- **Enforce baseline**: `{pipeline.get('enforce_baseline')}`",
        "",
        "## Coverage Summary",
        f"- **Backtest**: `{backtest.get('overall_status', 'missing')}` (total `{backtest.get('total', 0)}`)",
        f"- **Watch-bot**: `{watchbot.get('overall_status', 'missing')}` (total `{watchbot.get('total', 0)}`)",
        "",
        "## Baseline / Publish",
    ]
    lines.extend(
        _render_key_values(
            [
                ("Comparison baseline", publish.get("comparison_baseline_path") or "-"),
                ("Promoted baseline", publish.get("promoted_baseline_path") or "-"),
                ("Comparison artifact", publish.get("comparison_path") or "-"),
            ]
        )
    )
    lines.extend(
        [
            "",
            "## Key Artifacts",
        ]
    )
    lines.extend(
        _render_key_values(
            [
                ("Report root index", files.get("reports_root_index") or "-"),
                ("Report index", files.get("report_index") or "-"),
                ("Summary", files.get("summary") or "-"),
                ("Assertion", files.get("assertion") or "-"),
                ("Publish", files.get("publish") or "-"),
                ("Pipeline", files.get("pipeline") or "-"),
            ]
        )
    )
    lines.extend(
        [
            "",
            "## Next Commands",
        ]
    )
    if commands:
        for key, value in commands.items():
            lines.append(f"- **{key}**")
            lines.append("```bash")
            lines.append(str(value).strip())
            lines.append("```")
    else:
        lines.append("- 없음")

    lines.extend(
        [
            "",
            "## Checklist",
        ]
    )
    if checklist:
        for item in checklist:
            lines.append(f"- {item}")
    else:
        lines.append("- 없음")

    latest_report = reports_root_index.get("latest_report") or "-"
    latest_executed_report = reports_root_index.get("latest_executed_report") or "-"
    lines.extend(
        [
            "",
            "## Reports Root Snapshot",
            f"- **Latest report**: `{latest_report}`",
            f"- **Latest executed report**: `{latest_executed_report}`",
        ]
    )
    return "\n".join(lines) + "\n"


def write_markdown_report(
    *,
    report_dir: Path,
    suite: dict[str, Any],
    assertion: dict[str, Any],
    publish: dict[str, Any],
    promotion_manifest: dict[str, Any],
    report_index: dict[str, Any],
    reports_root_index: dict[str, Any],
    pipeline: dict[str, Any],
) -> Path:
    output_path = report_dir / "report.md"
    output_path.write_text(
        build_markdown(
            report_dir=report_dir,
            suite=suite,
            assertion=assertion,
            publish=publish,
            promotion_manifest=promotion_manifest,
            report_index=report_index,
            reports_root_index=reports_root_index,
            pipeline=pipeline,
        ),
        encoding="utf-8",
    )
    return output_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Render a markdown summary for an intraday validation report directory")
    parser.add_argument("--report-dir", required=True, help="Path to the suite report directory")
    parser.add_argument("--output", help="Optional markdown output path; defaults to <report-dir>/report.md")
    args = parser.parse_args()

    report_dir = Path(args.report_dir).resolve()
    suite = {
        "report_dir": str(report_dir),
        "summary": load_json(report_dir / "summary.json"),
        "manifest_path": str((report_dir / "manifest.json").resolve()),
        "backtest_path": str((report_dir / "backtest.json").resolve()) if (report_dir / "backtest.json").exists() else None,
        "watchbot_path": str((report_dir / "watchbot.json").resolve()) if (report_dir / "watchbot.json").exists() else None,
        "summary_path": str((report_dir / "summary.json").resolve()),
    }
    assertion = load_json(report_dir / "assertion.json")
    publish = load_json(report_dir / "publish.json")
    promotion_manifest = load_json(report_dir / "promotion_manifest.json")
    report_index = load_json(report_dir / "report_index.json")
    reports_root_index = load_json(report_dir.parent / "index.json")
    pipeline = load_json(report_dir / "pipeline.json")
    markdown = build_markdown(
        report_dir=report_dir,
        suite=suite,
        assertion=assertion,
        publish=publish,
        promotion_manifest=promotion_manifest,
        report_index=report_index,
        reports_root_index=reports_root_index,
        pipeline=pipeline,
    )
    output_path = Path(args.output).resolve() if args.output else report_dir / "report.md"
    output_path.write_text(markdown, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
