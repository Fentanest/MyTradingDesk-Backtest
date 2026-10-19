from pathlib import Path
import json


VALIDATION_ROOT = Path(__file__).resolve().parents[1] / "validation"
SUMMARY_PATH = (
    Path(__file__).resolve().parent / "fixtures/intraday-document/20260606T_doc_core_execute_r2/summary.json"
)
BASELINE_PATH = VALIDATION_ROOT / "baselines" / "20260606T_doc_core_execute_r2.json"
COMPARISON_PATH = (
    VALIDATION_ROOT
    / "comparisons"
    / "20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json"
)


DOC_CORE_PRESET_IDS = {
    "bb_volume_breakout_3m",
    "rsi_ema_pullback_3m",
    "opening_range_reclaim_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}
EXPECTED_PROGRESSIONS = {
    "orb_supercycle_trail_15m",
    "rsi_ema_pullback_3m",
    "vwap_compression_breakout_15m",
}


def test_document_executed_summary_covers_core_presets() -> None:
    summary = json.loads(SUMMARY_PATH.read_text(encoding="utf-8"))
    backtest_runs = summary["backtest"]["runs"]
    watchbot_runs = summary["watchbot"]["runs"]

    backtest_ids = {run["strategy_id"] for run in backtest_runs}
    watchbot_ids = {run["strategy_id"] for run in watchbot_runs}
    backtest_statuses = {run["strategy_id"]: run["status"] for run in backtest_runs}
    watchbot_statuses = {run["strategy_id"]: run["status"] for run in watchbot_runs}

    assert summary["overall_status"] == "passed"
    assert summary["backtest"]["passed"] == 7
    assert summary["backtest"]["failed"] == 0
    assert summary["watchbot"]["passed"] == 7
    assert summary["watchbot"]["failed"] == 0
    assert backtest_ids == DOC_CORE_PRESET_IDS
    assert watchbot_ids == DOC_CORE_PRESET_IDS
    assert all(backtest_statuses[preset_id] == "passed" for preset_id in DOC_CORE_PRESET_IDS)
    assert all(watchbot_statuses[preset_id] == "passed" for preset_id in DOC_CORE_PRESET_IDS)


def test_document_executed_baseline_promotes_passed_core_report() -> None:
    baseline = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))

    assert baseline["baseline_name"] == "20260606T_doc_core_execute_r2"
    assert baseline["overall_status"] == "passed"
    assert DOC_CORE_PRESET_IDS.issubset(set(baseline["strategy_ids"]))
    assert baseline["summary"]["overall_status"] == "passed"


def test_document_executed_comparison_records_expected_progressions_without_regressions() -> None:
    comparison = json.loads(COMPARISON_PATH.read_text(encoding="utf-8"))
    progressions = {
        item["key"] for item in comparison["comparison"]["backtest"]["progressions"]
    }

    assert comparison["passed"] is True
    assert comparison["comparison"]["baseline_overall_status"] == "failed"
    assert comparison["comparison"]["current_overall_status"] == "passed"
    assert comparison["comparison"]["has_regressions"] is False
    assert progressions == EXPECTED_PROGRESSIONS
