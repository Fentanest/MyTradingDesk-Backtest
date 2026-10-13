from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "index_intraday_validation_reports.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_reports_index", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_report_index_metadata_is_merged_into_reports_index(tmp_path: Path) -> None:
    module = _load_module()
    reports_dir = tmp_path / "reports"
    report_dir = reports_dir / "run-1"
    report_dir.mkdir(parents=True)
    (report_dir / "summary.json").write_text(
        json.dumps(
            {
                "overall_status": "passed",
                "backtest": {"overall_status": "passed", "mode": "executed", "total": 2},
                "watchbot": {"overall_status": "passed", "mode": "executed", "total": 2},
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    (report_dir / "manifest.json").write_text(
        json.dumps({"backtest_smoke_runs": [{"strategy_id": "demo"}]}, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    (report_dir / "report_index.json").write_text(
        json.dumps(
            {
                "files": {"report_markdown": "/tmp/run-1/report.md"},
                "baseline": {"comparison_baseline_path": "/tmp/base.json"},
                "next_commands": {"publish": "python publish.py"},
                "quick_commands": {"publish_and_promote": "python concrete_publish.py"},
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    payload = module.build_index(reports_dir)
    latest = payload["latest_report"]
    assert latest["files"]["report_markdown"] == "/tmp/run-1/report.md"
    assert latest["baseline"]["comparison_baseline_path"] == "/tmp/base.json"
    assert latest["next_commands"]["publish"] == "python publish.py"
    assert latest["quick_commands"]["publish_and_promote"] == "python concrete_publish.py"
