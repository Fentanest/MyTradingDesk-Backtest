from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "compare_intraday_validation_reports.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_compare", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_compare_summaries_detects_regression_from_passed_to_failed() -> None:
    module = _load_module()

    baseline = {
        "overall_status": "passed",
        "backtest": {
            "runs": [{"strategy_id": "opening_range_breakout_15m", "status": "passed"}],
        },
        "watchbot": {
            "runs": [{"strategy_id": "opening_range_breakout_15m", "stock_code": "005930", "status": "passed"}],
        },
    }
    current = {
        "overall_status": "failed",
        "backtest": {
            "runs": [{"strategy_id": "opening_range_breakout_15m", "status": "failed"}],
        },
        "watchbot": {
            "runs": [{"strategy_id": "opening_range_breakout_15m", "stock_code": "005930", "status": "passed"}],
        },
    }

    result = module.compare_summaries(baseline, current)

    assert result["has_regressions"] is True
    assert any(item["kind"] == "overall" for item in result["regressions"])
    assert any(item["kind"] == "backtest" for item in result["regressions"])


def test_compare_summaries_reports_progress_without_regression() -> None:
    module = _load_module()

    baseline = {
        "overall_status": "planned",
        "backtest": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "status": "planned"}],
        },
        "watchbot": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "stock_code": "005930", "status": "planned"}],
        },
    }
    current = {
        "overall_status": "passed",
        "backtest": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "status": "passed"}],
        },
        "watchbot": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "stock_code": "005930", "status": "passed"}],
        },
    }

    result = module.compare_summaries(baseline, current)

    assert result["has_regressions"] is False
    assert result["backtest"]["progressions"]
    assert result["watchbot"]["progressions"]


def test_compare_script_accepts_promoted_baseline_snapshot() -> None:
    module = _load_module()

    baseline_snapshot = {
        "baseline_name": "baseline-1",
        "summary": {
            "overall_status": "passed",
            "backtest": {
                "runs": [{"strategy_id": "rsi_ema_pullback_3m", "status": "passed"}],
            },
            "watchbot": {
                "runs": [{"strategy_id": "rsi_ema_pullback_3m", "stock_code": "005930", "status": "passed"}],
            },
        },
    }
    current_summary = {
        "overall_status": "partial",
        "backtest": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "status": "passed"}],
        },
        "watchbot": {
            "runs": [{"strategy_id": "rsi_ema_pullback_3m", "stock_code": "005930", "status": "planned"}],
        },
    }

    result = module.compare_summaries(module.extract_summary(baseline_snapshot), current_summary)

    assert result["has_regressions"] is True
    assert any(item["kind"] == "watchbot" for item in result["regressions"])
