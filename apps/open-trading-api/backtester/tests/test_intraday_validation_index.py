from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "index_intraday_validation_reports.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_index", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_build_index_tracks_latest_and_latest_executed_reports(tmp_path: Path) -> None:
    module = _load_module()

    report_a = tmp_path / "20260605T010000Z"
    report_a.mkdir()
    _write_json(
        report_a / "manifest.json",
        {
            "backtest_smoke_runs": [{"strategy_id": "opening_range_breakout_15m"}],
            "watchbot_invariant_runs": [{"strategy_id": "opening_range_breakout_15m"}],
        },
    )
    _write_json(
        report_a / "summary.json",
        {
            "generated_at": "2026-06-05T01:00:00Z",
            "overall_status": "planned",
            "backtest": {"overall_status": "planned", "total": 1, "mode": "planned"},
            "watchbot": {"overall_status": "planned", "total": 1, "mode": "planned"},
        },
    )

    report_b = tmp_path / "20260605T020000Z"
    report_b.mkdir()
    _write_json(
        report_b / "manifest.json",
        {
            "backtest_smoke_runs": [{"strategy_id": "orb_supercycle_trail_15m"}],
            "watchbot_invariant_runs": [{"strategy_id": "orb_supercycle_trail_15m"}],
        },
    )
    _write_json(
        report_b / "summary.json",
        {
            "generated_at": "2026-06-05T02:00:00Z",
            "overall_status": "passed",
            "backtest": {"overall_status": "passed", "total": 1, "mode": "executed"},
            "watchbot": {"overall_status": "passed", "total": 1, "mode": "executed"},
        },
    )

    index = module.build_index(tmp_path)

    assert index["total_reports"] == 2
    assert index["status_counts"] == {"planned": 1, "passed": 1}
    assert index["latest_report"]["report_name"] == "20260605T020000Z"
    assert index["latest_executed_report"]["report_name"] == "20260605T020000Z"
    assert index["latest_executed_report"]["strategy_ids"] == ["orb_supercycle_trail_15m"]

