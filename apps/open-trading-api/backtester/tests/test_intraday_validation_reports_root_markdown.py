from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_reports_root_markdown.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_reports_root_markdown", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_build_markdown_lists_recent_reports_and_baseline_paths(tmp_path: Path) -> None:
    module = _load_module()
    reports_root = tmp_path / "reports"
    run_dir = reports_root / "run-20260605-120000"
    run_dir.mkdir(parents=True)
    (run_dir / "report_index.json").write_text(
        json.dumps(
            {
                "passed": True,
                "overall_status": "passed",
                "backtest_status": "passed",
                "watchbot_status": "partial",
                "assertion_passed": True,
                "comparison_passed": False,
                "files": {
                    "report_index": str((run_dir / "report_index.json").resolve()),
                    "report_markdown": str((run_dir / "report.md").resolve()),
                    "pipeline": str((run_dir / "pipeline.json").resolve()),
                },
                "quick_commands": {
                    "assert_report": "python concrete_assert.py",
                    "publish_and_promote": "python concrete_publish.py",
                },
                "baseline": {
                    "planned_baseline_path": "/tmp/planned.json",
                    "promoted_baseline_path": "/tmp/promoted.json",
                    "comparison_path": "/tmp/comparison.json",
                },
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    markdown = module.build_markdown(
        reports_root_dir=reports_root,
        reports_root_index={
            "latest_report": "run-20260605-120000",
            "latest_executed_report": "run-20260605-120000",
            "overall_status_counts": {"passed": 1},
        },
        recent_reports=module.collect_recent_report_indices(reports_root),
    )

    assert "# Intraday Validation Reports Dashboard" in markdown
    assert "`validation/OVERVIEW.md`" in markdown
    assert "**Latest report**: `run-20260605-120000`" in markdown
    assert "`passed`: `1`" in markdown
    assert "| run-20260605-120000 | PASS | PASS | PASS | PARTIAL | PASS | FAIL |" in markdown
    assert "**Promoted baseline**: `/tmp/promoted.json`" in markdown
    assert "`report.md`: `" in markdown
    assert "## Latest Report Quick Links" in markdown
    assert "python concrete_assert.py" in markdown
    assert "python concrete_publish.py" in markdown
