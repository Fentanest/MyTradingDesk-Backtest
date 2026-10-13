from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "render_intraday_validation_baselines_markdown.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_baselines_markdown", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_build_markdown_lists_latest_baseline_and_recent_rows(tmp_path: Path) -> None:
    module = _load_module()
    baselines_dir = tmp_path / "baselines"
    baselines_dir.mkdir(parents=True)
    (baselines_dir / "20260605T030000Z.json").write_text(
        json.dumps(
            {
                "baseline_name": "20260605T030000Z",
                "promoted_at": "2026-06-05T03:10:00Z",
                "overall_status": "passed",
                "strategy_ids": ["a", "b", "c"],
                "report_dir": "/tmp/report-1",
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    index_payload = module.baselines_index.build_index(baselines_dir)
    markdown = module.build_markdown(baselines_dir=baselines_dir, index_payload=index_payload)

    assert "# Intraday Validation Baselines Dashboard" in markdown
    assert "`validation/OVERVIEW.md`" in markdown
    assert "**Latest baseline**: `20260605T030000Z`" in markdown
    assert "`passed`: `1`" in markdown
    assert "| 20260605T030000Z | PASS | 2026-06-05T03:10:00Z | 3 | /tmp/report-1 |" in markdown
    assert "## Common Commands" in markdown
    assert "check_intraday_validation_against_baseline.py" in markdown
    assert "promote_intraday_validation_baseline.py" in markdown
