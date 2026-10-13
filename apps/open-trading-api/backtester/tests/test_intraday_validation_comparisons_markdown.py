from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_comparisons_markdown.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_comparisons_markdown", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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
