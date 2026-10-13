from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_overview_markdown.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_overview_markdown", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_build_markdown_lists_reports_baselines_and_comparisons(tmp_path: Path) -> None:
    module = _load_module()
    markdown = module.build_markdown(
        validation_dir=tmp_path / "validation",
        reports_root_index={
            "total_reports": 3,
            "latest_report": {
                "report_name": "run-3",
                "overall_status": "passed",
                "report_dir": "/tmp/reports/run-3",
                "quick_commands": {
                    "check_against_reference_baseline": "python concrete_check.py",
                    "publish_and_promote": "python concrete_publish.py",
                },
            },
            "latest_executed_report": {"report_name": "run-2", "overall_status": "passed"},
            "status_counts": {"passed": 2, "planned": 1},
        },
        baselines_index_payload={
            "total_baselines": 2,
            "status_counts": {"passed": 2},
            "latest_baseline": {
                "baseline_name": "20260605T030000Z",
                "overall_status": "passed",
                "baseline_path": "/tmp/baselines/20260605T030000Z.json",
            },
        },
        comparison_rows=[
            {
                "comparison_name": "run-3__vs__20260605T030000Z",
                "comparison_path": "/tmp/comparisons/run-3__vs__20260605T030000Z.json",
                "passed": False,
            }
        ],
    )

    assert "# Intraday Validation Overview" in markdown
    assert "**Latest report**: `run-3`" in markdown
    assert "**Latest executed report**: `run-2`" in markdown
    assert "**Latest baseline**: `20260605T030000Z`" in markdown
    assert "**Latest comparison**: `run-3__vs__20260605T030000Z`" in markdown
    assert "`validation/reports/README.md`" in markdown
    assert "`validation/baselines/DASHBOARD.md`" in markdown
    assert "`validation/comparisons/DASHBOARD.md`" in markdown
    assert "## Recommended Read Order" in markdown
    assert "## Quick Links" in markdown
    assert "run_intraday_validation_pipeline.py" in markdown
    assert "python concrete_check.py" in markdown
    assert "python concrete_publish.py" in markdown
    assert "/tmp/reports/run-3" in markdown
