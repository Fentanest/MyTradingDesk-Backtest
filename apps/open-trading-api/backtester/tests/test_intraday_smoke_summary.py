from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "summarize_intraday_smoke_results.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_smoke_summary", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_summary_marks_completed_backtest_as_passed() -> None:
    module = _load_module()
    summary = module.build_summary(
        backtest_payload={
            "executed_runs": [
                {
                    "strategy_id": "opening_range_breakout_15m",
                    "job_id": "bt-1",
                    "state": "completed",
                    "result": {"success": True},
                }
            ]
        },
    )

    assert summary["backtest"]["overall_status"] == "passed"
    assert summary["overall_status"] == "passed"


def test_summary_marks_failed_backtest_states() -> None:
    module = _load_module()
    summary = module.build_summary(
        backtest_payload={
            "executed_runs": [
                {
                    "strategy_id": "rsi_ema_pullback_3m",
                    "job_id": "bt-2",
                    "state": "failed",
                    "result": None,
                }
            ]
        },
    )

    assert summary["backtest"]["overall_status"] == "failed"
    assert summary["backtest"]["runs"][0]["issues"] == ["state=failed"]
    assert summary["overall_status"] == "failed"


def test_summary_distinguishes_planned_payloads() -> None:
    module = _load_module()
    summary = module.build_summary(
        backtest_payload={
            "backtest_smoke_runs": [
                {"strategy_id": "volume_spike_reclaim_3m", "signal_timeframe": "3m"}
            ]
        },
    )

    assert summary["backtest"]["overall_status"] == "planned"
    assert summary["overall_status"] == "planned"
