from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_report_markdown.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_markdown", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_build_markdown_contains_statuses_commands_and_artifacts(tmp_path: Path) -> None:
    module = _load_module()
    report_dir = tmp_path / "reports" / "run-1"
    report_dir.mkdir(parents=True)

    markdown = module.build_markdown(
        report_dir=report_dir,
        suite={
            "report_dir": str(report_dir.resolve()),
            "summary": {
                "overall_status": "passed",
                "backtest": {"overall_status": "passed", "total": 5},
                "watchbot": {"overall_status": "partial", "total": 5},
            },
        },
        assertion={"passed": True},
        publish={
            "comparison_baseline_path": "/tmp/baseline.json",
            "promoted_baseline_path": "/tmp/promoted.json",
            "comparison_path": "/tmp/comparison.json",
            "comparison": {"passed": False},
        },
        promotion_manifest={
            "commands": {
                "promote": "python promote.py --report-dir /tmp/report",
            },
            "checklist": [
                "summary.json을 먼저 확인한다",
                "baseline comparison 회귀를 읽는다",
            ],
        },
        report_index={
            "files": {
                "reports_root_index": "/tmp/reports/index.json",
                "report_index": "/tmp/report/report_index.json",
                "summary": "/tmp/report/summary.json",
                "assertion": "/tmp/report/assertion.json",
                "publish": "/tmp/report/publish.json",
                "pipeline": "/tmp/report/pipeline.json",
            },
        },
        reports_root_index={
            "latest_report": "run-1",
            "latest_executed_report": "run-0",
        },
        pipeline={"passed": True, "enforce_baseline": False},
    )

    assert "# Intraday Validation Report: run-1" in markdown
    assert "**Pipeline**: `PASS`" in markdown
    assert "**Baseline comparison**: `FAIL`" in markdown
    assert "python promote.py --report-dir /tmp/report" in markdown
    assert "summary.json을 먼저 확인한다" in markdown
    assert "/tmp/report/pipeline.json" in markdown
    assert "**Latest executed report**: `run-0`" in markdown
