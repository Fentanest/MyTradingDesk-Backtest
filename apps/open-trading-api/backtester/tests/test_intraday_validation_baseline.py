from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "promote_intraday_validation_baseline.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_baseline", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_build_baseline_snapshot_embeds_summary_and_manifest(tmp_path: Path) -> None:
    module = _load_module()

    report_dir = tmp_path / "20260605T030000Z"
    report_dir.mkdir()
    summary = {
        "generated_at": "2026-06-05T03:00:00Z",
        "overall_status": "passed",
        "backtest": {"overall_status": "passed", "total": 1, "mode": "executed"},
        "watchbot": {"overall_status": "passed", "total": 1, "mode": "executed"},
    }
    manifest = {
        "backtest_smoke_runs": [{"strategy_id": "opening_range_breakout_15m"}],
        "watchbot_invariant_runs": [{"strategy_id": "orb_supercycle_trail_15m"}],
    }

    snapshot = module.build_baseline_snapshot(report_dir, summary, manifest)

    assert snapshot["baseline_name"] == "20260605T030000Z"
    assert snapshot["overall_status"] == "passed"
    assert snapshot["strategy_ids"] == [
        "opening_range_breakout_15m",
        "orb_supercycle_trail_15m",
    ]
    assert snapshot["summary"] == summary
    assert snapshot["manifest"] == manifest
