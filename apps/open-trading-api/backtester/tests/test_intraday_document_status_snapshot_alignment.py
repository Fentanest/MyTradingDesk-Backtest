from pathlib import Path
import json


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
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


def test_document_status_snapshot_matches_executed_evidence() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    summary = json.loads(SUMMARY_PATH.read_text(encoding="utf-8"))
    baseline = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))
    comparison = json.loads(COMPARISON_PATH.read_text(encoding="utf-8"))

    expected_doc_tokens = [
        "apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2",
        "apps/open-trading-api/backtester/validation/baselines/20260606T_doc_core_execute_r2.json",
        "apps/open-trading-api/backtester/validation/comparisons/20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json",
        "document-core backtest smoke: 7 / 7 passed",
        "document-core watch-bot invariant: 7 / 7 passed",
        "20260606T_doc_core_execute_r2",
        "orb_supercycle_trail_15m",
        "rsi_ema_pullback_3m",
        "vwap_compression_breakout_15m",
    ]

    missing_tokens = [token for token in expected_doc_tokens if token not in doc_text]
    assert not missing_tokens, f"document snapshot missing tokens: {missing_tokens}"

    assert summary["backtest"]["passed"] == 7
    assert summary["backtest"]["failed"] == 0
    assert summary["watchbot"]["passed"] == 7
    assert summary["watchbot"]["failed"] == 0
    assert baseline["baseline_name"] == "20260606T_doc_core_execute_r2"
    assert baseline["overall_status"] == "passed"
    assert comparison["comparison"]["baseline_overall_status"] == "failed"
    assert comparison["comparison"]["current_overall_status"] == "passed"
