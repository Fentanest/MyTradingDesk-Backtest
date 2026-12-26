from __future__ import annotations

import json
import sys
from pathlib import Path

from intraday_validation_test_support import load_validation_module

BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_comparisons_markdown.py"


def _load_module():
    return load_validation_module(SCRIPT, "intraday_validation_comparisons_markdown")


def test_build_markdown_lists_recent_comparisons_and_regression_counts(tmp_path: Path) -> None:
    module = _load_module()
    comparisons_dir = tmp_path / "comparisons"
    comparisons_dir.mkdir(parents=True)
    (comparisons_dir / "run-2__vs__run-1.json").write_text(
        json.dumps(
            {
                "baseline_path": "/tmp/baselines/run-1.json",
                "current_path": "/tmp/reports/run-2",
                "passed": False,
                "comparison": {
                    "overall_regressed": True,
                    "regressions": [{"kind": "overall"}],
                },
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    rows = module.collect_comparisons(comparisons_dir)
    markdown = module.build_markdown(comparisons_dir=comparisons_dir, rows=rows)

    assert "# Intraday Validation Comparisons Dashboard" in markdown
    assert "`validation/OVERVIEW.md`" in markdown
    assert "**Total comparisons**: `1`" in markdown
    assert "**Failed**: `1`" in markdown
    assert "| run-2__vs__run-1 | FAIL | 1 | YES | /tmp/baselines/run-1.json | /tmp/reports/run-2 |" in markdown
    assert "## Common Commands" in markdown
    assert "compare_intraday_validation_reports.py" in markdown
    assert "check_intraday_validation_against_baseline.py" in markdown


def test_main_writes_default_dashboard_and_custom_output(tmp_path: Path, monkeypatch) -> None:
    module = _load_module()
    comparisons_dir = tmp_path / "comparisons"
    comparisons_dir.mkdir(parents=True)
    (comparisons_dir / "run-2__vs__run-1.json").write_text(
        json.dumps(
            {
                "baseline_path": "/tmp/baselines/run-1.json",
                "current_path": "/tmp/reports/run-2",
                "passed": True,
                "comparison": {
                    "overall_regressed": False,
                    "regressions": [],
                },
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    monkeypatch.setattr(sys, "argv", [str(SCRIPT), "--comparisons-dir", str(comparisons_dir)])
    assert module.main() == 0
    default_dashboard = (comparisons_dir / "DASHBOARD.md").read_text(encoding="utf-8")
    assert "# Intraday Validation Comparisons Dashboard" in default_dashboard
    assert "**Total comparisons**: `1`" in default_dashboard
    assert "**Passed**: `1`" in default_dashboard

    custom_output = tmp_path / "custom" / "COMPARISONS.md"
    assert module.main(["--comparisons-dir", str(comparisons_dir), "--output", str(custom_output)]) == 0
    assert custom_output.read_text(encoding="utf-8") == default_dashboard
