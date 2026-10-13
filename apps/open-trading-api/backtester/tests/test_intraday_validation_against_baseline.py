from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "check_intraday_validation_against_baseline.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_against_baseline", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_resolve_latest_baseline_from_directory(tmp_path: Path) -> None:
    module = _load_module()

    _write_json(
        tmp_path / "20260605T010000Z.json",
        {
            "baseline_name": "20260605T010000Z",
            "promoted_at": "2026-06-05T01:10:00Z",
            "overall_status": "passed",
            "summary": {"overall_status": "passed"},
        },
    )
    latest = tmp_path / "20260605T020000Z.json"
    _write_json(
        latest,
        {
            "baseline_name": "20260605T020000Z",
            "promoted_at": "2026-06-05T02:10:00Z",
            "overall_status": "passed",
            "summary": {"overall_status": "passed"},
        },
    )

    resolved = module.resolve_baseline_path(baseline=None, baselines_dir=str(tmp_path))
    assert resolved == latest.resolve()


def test_build_check_result_reports_regression_against_baseline_snapshot(tmp_path: Path) -> None:
    module = _load_module()

    baseline = tmp_path / "baseline.json"
    _write_json(
        baseline,
        {
            "baseline_name": "baseline",
            "summary": {
                "overall_status": "passed",
                "backtest": {
                    "runs": [{"strategy_id": "opening_range_breakout_15m", "status": "passed"}],
                },
                "watchbot": {
                    "runs": [{"strategy_id": "opening_range_breakout_15m", "stock_code": "005930", "status": "passed"}],
                },
            },
        },
    )

    current = tmp_path / "summary.json"
    _write_json(
        current,
        {
            "overall_status": "failed",
            "backtest": {
                "runs": [{"strategy_id": "opening_range_breakout_15m", "status": "failed"}],
            },
            "watchbot": {
                "runs": [{"strategy_id": "opening_range_breakout_15m", "stock_code": "005930", "status": "passed"}],
            },
        },
    )

    result = module.build_check_result(baseline_path=baseline, current_path=current)

    assert result["passed"] is False
    assert result["comparison"]["has_regressions"] is True
