from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "publish_intraday_validation_artifacts.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_publish", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_canonical_paths_follow_report_and_baseline_names(tmp_path: Path) -> None:
    module = _load_module()

    report_dir = tmp_path / "reports" / "20260605T040000Z"
    baselines_dir = tmp_path / "baselines"
    comparisons_dir = tmp_path / "comparisons"

    assert module.canonical_report_name(report_dir) == "20260605T040000Z"
    assert module.canonical_baseline_path(baselines_dir, "20260605T040000Z") == (
        baselines_dir / "20260605T040000Z.json"
    )
    assert module.canonical_comparison_path(
        comparisons_dir,
        "20260605T040000Z",
        "20260605T030000Z",
    ) == (comparisons_dir / "20260605T040000Z__vs__20260605T030000Z.json")


def test_publish_artifacts_promotes_baseline_and_writes_comparison(tmp_path: Path) -> None:
    module = _load_module()

    report_dir = tmp_path / "reports" / "20260605T040000Z"
    report_dir.mkdir(parents=True)
    _write_json(
        report_dir / "manifest.json",
        {
            "backtest_smoke_runs": [{"strategy_id": "opening_range_breakout_15m"}],
            "watchbot_invariant_runs": [{"strategy_id": "opening_range_breakout_15m"}],
        },
    )
    _write_json(
        report_dir / "summary.json",
        {
            "overall_status": "passed",
            "backtest": {
                "runs": [{"strategy_id": "opening_range_breakout_15m", "status": "passed"}],
            },
            "watchbot": {
                "runs": [{"strategy_id": "opening_range_breakout_15m", "stock_code": "005930", "status": "passed"}],
            },
        },
    )
    existing_baseline = tmp_path / "baselines" / "20260605T030000Z.json"
    _write_json(
        existing_baseline,
        {
            "baseline_name": "20260605T030000Z",
            "promoted_at": "2026-06-05T03:10:00Z",
            "overall_status": "passed",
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

    result = module.publish_artifacts(
        report_dir=report_dir,
        baselines_dir=tmp_path / "baselines",
        comparisons_dir=tmp_path / "comparisons",
        baseline=None,
        promote_baseline=True,
    )

    baseline_path = Path(result["planned_baseline_path"])
    comparison_path = Path(result["comparison_path"])

    assert baseline_path.exists()
    assert comparison_path.exists()
    assert result["comparison_baseline_path"] == str(existing_baseline.resolve())
    assert result["promoted_baseline_path"] == str(baseline_path.resolve())
    assert result["comparison"]["passed"] is True
