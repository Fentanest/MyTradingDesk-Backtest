#!/usr/bin/env python3
"""Run the intraday validation suite, assert it, then publish artifacts.

This orchestration script connects the Phase 5 assets into one operational rail:
- validation suite report generation
- assertion gate
- baseline/comparison artifact publish

It still supports dry-run planning. Baseline regression enforcement is optional
so planning-only runs do not fail just because they are not executed evidence.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
if str(BACKTESTER_ROOT) not in sys.path:
    sys.path.insert(0, str(BACKTESTER_ROOT))

import validation.assert_intraday_validation_report as assertion_runner  # type: ignore
import validation.build_intraday_validation_promotion_manifest as promotion_runner  # type: ignore
import validation.index_intraday_validation_reports as reports_index_runner  # type: ignore
import validation.publish_intraday_validation_artifacts as publish_runner  # type: ignore
import validation.render_intraday_validation_baselines_markdown as baselines_markdown_runner  # type: ignore
import validation.render_intraday_validation_comparisons_markdown as comparisons_markdown_runner  # type: ignore
import validation.render_intraday_validation_overview_markdown as overview_markdown_runner  # type: ignore
import validation.render_intraday_validation_report_markdown as markdown_runner  # type: ignore
import validation.render_intraday_validation_reports_root_markdown as reports_root_markdown_runner  # type: ignore
import validation.run_intraday_validation_suite as suite_runner  # type: ignore


DEFAULT_BASELINES_DIR = BACKTESTER_ROOT / "validation" / "baselines"
DEFAULT_COMPARISONS_DIR = BACKTESTER_ROOT / "validation" / "comparisons"


def write_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def build_quick_commands(
    *,
    report_dir: Path,
    baselines_dir: Path,
    comparisons_dir: Path,
    publish: dict[str, Any],
) -> dict[str, str]:
    report_dir_arg = str(report_dir.resolve())
    baselines_dir_arg = str(baselines_dir.resolve())
    comparisons_dir_arg = str(comparisons_dir.resolve())
    reference_baseline = publish.get("comparison_baseline_path") or ""

    commands = {
        "assert_report": (
            "python apps/open-trading-api/backtester/validation/"
            f"assert_intraday_validation_report.py --report {report_dir_arg} --pretty"
        ),
        "build_promotion_manifest": (
            "python apps/open-trading-api/backtester/validation/"
            f"build_intraday_validation_promotion_manifest.py --report-dir {report_dir_arg} "
            f"--baselines-dir {baselines_dir_arg} --comparisons-dir {comparisons_dir_arg} --pretty"
        ),
        "publish_and_promote": (
            "python apps/open-trading-api/backtester/validation/"
            f"publish_intraday_validation_artifacts.py --report-dir {report_dir_arg} "
            f"--baselines-dir {baselines_dir_arg} --comparisons-dir {comparisons_dir_arg} "
            "--promote-baseline --pretty"
        ),
    }
    if reference_baseline:
        commands["check_against_reference_baseline"] = (
            "python apps/open-trading-api/backtester/validation/"
            f"check_intraday_validation_against_baseline.py --current {report_dir_arg} "
            f"--baseline {reference_baseline} --pretty"
        )
        commands["compare_against_reference_baseline"] = (
            "python apps/open-trading-api/backtester/validation/"
            f"compare_intraday_validation_reports.py --baseline {reference_baseline} "
            f"--current {report_dir_arg} --pretty"
        )
    else:
        commands["check_against_reference_baseline"] = (
            "python apps/open-trading-api/backtester/validation/"
            f"check_intraday_validation_against_baseline.py --current {report_dir_arg} "
            f"--baselines-dir {baselines_dir_arg} --pretty"
        )
        commands["compare_against_reference_baseline"] = (
            "python apps/open-trading-api/backtester/validation/"
            f"compare_intraday_validation_reports.py --baseline /abs/path/to/baseline.json "
            f"--current {report_dir_arg} --pretty"
        )
    return commands


def build_report_index(
    *,
    suite: dict[str, Any],
    assertion: dict[str, Any],
    publish: dict[str, Any],
    promotion_manifest: dict[str, Any],
    quick_commands: dict[str, str],
    paths: dict[str, Path],
    passed: bool,
    enforce_baseline: bool,
) -> dict[str, Any]:
    return {
        "report_dir": suite["report_dir"],
        "reports_root_dir": str(Path(suite["report_dir"]).parent.resolve()),
        "passed": passed,
        "enforce_baseline": enforce_baseline,
        "overall_status": ((suite.get("summary") or {}).get("overall_status") or "missing"),
        "backtest_status": (((suite.get("summary") or {}).get("backtest") or {}).get("overall_status") or "missing"),
        "assertion_passed": assertion.get("passed"),
        "comparison_passed": (publish.get("comparison") or {}).get("passed")
        if isinstance(publish.get("comparison"), dict)
        else None,
        "files": {
            "manifest": suite.get("manifest_path"),
            "backtest": suite.get("backtest_path"),
            "summary": suite.get("summary_path"),
            "assertion": str(paths["assertion"].resolve()),
            "publish": str(paths["publish"].resolve()),
            "promotion_manifest": str(paths["promotion_manifest"].resolve()),
            "pipeline": str(paths["pipeline"].resolve()),
            "report_index": str(paths["report_index"].resolve()),
            "reports_root_index": str(paths["reports_root_index"].resolve()),
            "report_markdown": str(paths["markdown_report"].resolve()),
            "reports_root_markdown": str(paths["reports_root_markdown"].resolve()),
            "baselines_dashboard": str(paths["baselines_dashboard"].resolve()),
            "comparisons_dashboard": str(paths["comparisons_dashboard"].resolve()),
            "validation_overview": str(paths["validation_overview"].resolve()),
        },
        "baseline": {
            "planned_baseline_path": publish.get("planned_baseline_path"),
            "comparison_baseline_path": publish.get("comparison_baseline_path"),
            "promoted_baseline_path": publish.get("promoted_baseline_path"),
            "comparison_path": publish.get("comparison_path"),
        },
        "next_commands": (promotion_manifest.get("commands") or {}),
        "quick_commands": quick_commands,
        "checklist": promotion_manifest.get("checklist") or [],
    }


def run_pipeline(
    *,
    matrix_path: Path,
    templates_dir: Path,
    reports_dir: Path,
    report_name: str | None,
    base_url: str,
    mode: str,
    start_date: str,
    end_date: str,
    initial_capital: float,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
    broker: str | None = None,
    timeout_seconds: float,
    poll_interval_seconds: float,
    execute: bool,
    strategy_ids: set[str] | None,
    allow_partial: bool,
    allow_planned: bool,
    require_backtest: bool,
    baselines_dir: Path,
    comparisons_dir: Path,
    baseline: Path | None,
    promote_baseline: bool,
    enforce_baseline: bool,
) -> dict[str, Any]:
    suite = suite_runner.run_suite(
        matrix_path=matrix_path,
        templates_dir=templates_dir,
        reports_dir=reports_dir,
        report_name=report_name,
        base_url=base_url,
        mode=mode,
        start_date=start_date,
        end_date=end_date,
        initial_capital=initial_capital,
        commission_rate=commission_rate,
        tax_rate=tax_rate,
        slippage=slippage,
        broker=broker,
        timeout_seconds=timeout_seconds,
        poll_interval_seconds=poll_interval_seconds,
        execute=execute,
        strategy_ids=strategy_ids,
    )
    report_dir = Path(suite["report_dir"])

    assertion = assertion_runner.build_assertion(
        suite["summary"],
        allow_partial=allow_partial,
        allow_planned=allow_planned,
        require_backtest=require_backtest,
    )

    publish = publish_runner.publish_artifacts(
        report_dir=Path(suite["report_dir"]),
        baselines_dir=baselines_dir,
        comparisons_dir=comparisons_dir,
        baseline=baseline,
        promote_baseline=promote_baseline,
    )
    promotion_manifest = promotion_runner.build_promotion_manifest(
        report_dir=report_dir,
        baselines_dir=baselines_dir,
        comparisons_dir=comparisons_dir,
        baseline=baseline,
    )

    comparison = publish.get("comparison")
    comparison_passed = comparison.get("passed") if isinstance(comparison, dict) else None
    passed = bool(assertion.get("passed"))
    if enforce_baseline and comparison_passed is False:
        passed = False

    payload = {
        "suite": suite,
        "assertion": assertion,
        "publish": publish,
        "promotion_manifest": promotion_manifest,
        "enforce_baseline": enforce_baseline,
        "passed": passed,
    }
    quick_commands = build_quick_commands(
        report_dir=report_dir,
        baselines_dir=baselines_dir,
        comparisons_dir=comparisons_dir,
        publish=publish,
    )
    assertion_path = report_dir / "assertion.json"
    publish_path = report_dir / "publish.json"
    promotion_manifest_path = report_dir / "promotion_manifest.json"
    pipeline_path = report_dir / "pipeline.json"
    report_index_path = report_dir / "report_index.json"
    reports_root_index_path = report_dir.parent / "index.json"
    markdown_report_path = report_dir / "report.md"
    reports_root_markdown_path = report_dir.parent / "README.md"
    baselines_dashboard_path = baselines_dir / "DASHBOARD.md"
    comparisons_dashboard_path = comparisons_dir / "DASHBOARD.md"
    # The report root is an injectable validation workspace in tests and ad-hoc
    # runs.  Keep every generated artifact inside that workspace instead of
    # leaking one write into the repository's checked-out validation directory.
    validation_dir = report_dir.parent.parent
    validation_overview_path = validation_dir / "OVERVIEW.md"
    paths = {
        "assertion": assertion_path,
        "publish": publish_path,
        "promotion_manifest": promotion_manifest_path,
        "pipeline": pipeline_path,
        "report_index": report_index_path,
        "reports_root_index": reports_root_index_path,
        "markdown_report": markdown_report_path,
        "reports_root_markdown": reports_root_markdown_path,
        "baselines_dashboard": baselines_dashboard_path,
        "comparisons_dashboard": comparisons_dashboard_path,
        "validation_overview": validation_overview_path,
    }
    write_json(assertion_path, assertion)
    write_json(publish_path, publish)
    write_json(promotion_manifest_path, promotion_manifest)
    write_json(pipeline_path, payload)
    report_index = build_report_index(
        suite=suite,
        assertion=assertion,
        publish=publish,
        promotion_manifest=promotion_manifest,
        quick_commands=quick_commands,
        paths=paths,
        passed=passed,
        enforce_baseline=enforce_baseline,
    )
    write_json(report_index_path, report_index)
    reports_root_index = reports_index_runner.build_index(report_dir.parent)
    write_json(reports_root_index_path, reports_root_index)
    markdown_runner.write_markdown_report(
        report_dir=report_dir,
        suite=suite,
        assertion=assertion,
        publish=publish,
        promotion_manifest=promotion_manifest,
        report_index=report_index,
        reports_root_index=reports_root_index,
        pipeline=payload,
    )
    reports_root_markdown_runner.write_reports_root_markdown(
        reports_root_dir=report_dir.parent,
        reports_root_index=reports_root_index,
    )
    baselines_markdown_runner.write_baselines_markdown(
        baselines_dir=baselines_dir,
    )
    comparisons_markdown_runner.write_comparisons_markdown(
        comparisons_dir=comparisons_dir,
    )
    overview_markdown_runner.write_overview_markdown(
        validation_dir=validation_dir,
    )
    payload["assertion_path"] = str(assertion_path.resolve())
    payload["publish_path"] = str(publish_path.resolve())
    payload["promotion_manifest_path"] = str(promotion_manifest_path.resolve())
    payload["pipeline_path"] = str(pipeline_path.resolve())
    payload["report_index_path"] = str(report_index_path.resolve())
    payload["reports_root_index_path"] = str(reports_root_index_path.resolve())
    payload["markdown_report_path"] = str(markdown_report_path.resolve())
    payload["reports_root_markdown_path"] = str(reports_root_markdown_path.resolve())
    payload["baselines_dashboard_path"] = str(baselines_dashboard_path.resolve())
    payload["comparisons_dashboard_path"] = str(comparisons_dashboard_path.resolve())
    payload["validation_overview_path"] = str(validation_overview_path.resolve())
    payload["quick_commands"] = quick_commands
    write_json(pipeline_path, payload)
    return payload


def main() -> int:
    parser = argparse.ArgumentParser(description="Run the intraday validation pipeline")
    parser.add_argument("--matrix", default=str(suite_runner.DEFAULT_MATRIX_PATH), help="Path to the intraday preset matrix JSON")
    parser.add_argument("--templates", default=str(suite_runner.DEFAULT_TEMPLATES_DIR), help="Path to the preset templates directory")
    parser.add_argument("--reports-dir", default=str(suite_runner.DEFAULT_REPORTS_DIR), help="Directory where suite reports should be stored")
    parser.add_argument("--report-name", help="Optional report directory name; defaults to a UTC timestamp")
    parser.add_argument("--base-url", default=suite_runner.DEFAULT_BASE_URL, help="Base URL of the API gateway")
    parser.add_argument("--mode", default="prod", help="Trading mode query/body value")
    parser.add_argument("--start-date", required=True, help="Backtest smoke start date (YYYY-MM-DD)")
    parser.add_argument("--end-date", required=True, help="Backtest smoke end date (YYYY-MM-DD)")
    parser.add_argument("--initial-capital", type=float, default=100_000_000, help="Backtest smoke initial capital")
    parser.add_argument("--commission-rate", type=float, default=None, help="Backtest smoke commission rate (omit = official basic rate table)")
    parser.add_argument("--tax-rate", type=float, default=None, help="Backtest smoke sell tax rate (omit = per-instrument basic rate)")
    parser.add_argument("--slippage", type=float, default=None, help="Backtest smoke slippage (omit = 0)")
    parser.add_argument("--broker", default=None, help="Broker id for commission defaults (kiwoom/toss/ls/kis_bankis/kis_branch)")
    parser.add_argument("--timeout-seconds", type=float, default=30.0, help="HTTP timeout")
    parser.add_argument("--poll-interval-seconds", type=float, default=2.0, help="Backtest status polling interval")
    parser.add_argument("--strategy-id", action="append", default=[], help="Limit to specific strategy_id (repeatable)")
    parser.add_argument("--execute", action="store_true", help="Actually run backtest smoke instead of dry-run planning")
    parser.add_argument("--allow-partial", action="store_true", help="Treat partial assertion results as passing")
    parser.add_argument("--allow-planned", action="store_true", help="Treat planned-only assertion results as passing")
    parser.add_argument("--skip-backtest", action="store_true", help="Do not require backtest coverage in the assertion gate")
    parser.add_argument("--baselines-dir", default=str(DEFAULT_BASELINES_DIR), help="Committed baselines directory")
    parser.add_argument("--comparisons-dir", default=str(DEFAULT_COMPARISONS_DIR), help="Comparison artifacts directory")
    parser.add_argument("--baseline", help="Optional explicit baseline snapshot path")
    parser.add_argument("--promote-baseline", action="store_true", help="Promote the current suite report as a baseline snapshot")
    parser.add_argument("--enforce-baseline", action="store_true", help="Fail the pipeline when the published baseline comparison reports regressions")
    parser.add_argument("--output", default="-", help="Output path for the pipeline JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    payload = run_pipeline(
        matrix_path=Path(args.matrix),
        templates_dir=Path(args.templates),
        reports_dir=Path(args.reports_dir),
        report_name=args.report_name,
        base_url=args.base_url,
        mode=args.mode,
        start_date=args.start_date,
        end_date=args.end_date,
        initial_capital=args.initial_capital,
        commission_rate=args.commission_rate,
        tax_rate=args.tax_rate,
        slippage=args.slippage,
        broker=args.broker,
        timeout_seconds=args.timeout_seconds,
        poll_interval_seconds=args.poll_interval_seconds,
        execute=args.execute,
        strategy_ids={item.strip() for item in args.strategy_id if item and item.strip()} or None,
        allow_partial=args.allow_partial,
        allow_planned=args.allow_planned,
        require_backtest=not args.skip_backtest,
        baselines_dir=Path(args.baselines_dir),
        comparisons_dir=Path(args.comparisons_dir),
        baseline=Path(args.baseline) if args.baseline else None,
        promote_baseline=args.promote_baseline,
        enforce_baseline=args.enforce_baseline,
    )

    output = json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None)
    if args.output == "-":
        print(output)
    else:
        Path(args.output).write_text(output + ("\n" if not output.endswith("\n") else ""), encoding="utf-8")
    return 0 if payload["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
