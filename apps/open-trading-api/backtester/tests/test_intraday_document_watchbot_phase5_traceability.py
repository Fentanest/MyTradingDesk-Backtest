from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEST_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"
WATCHBOT_EXECUTION_PATH = TEST_ROOT / "test_intraday_document_watchbot_execution_coverage.py"
PHASE5_TRACEABILITY_PATH = TEST_ROOT / "test_intraday_document_phase5_evidence_traceability.py"
PHASE_PLAN_COVERAGE_PATH = (
    TEST_ROOT / "test_intraday_document_phase_and_validation_plan_coverage.py"
)
LATE_VALIDATION_SUITE_PATH = (
    TEST_ROOT / "test_intraday_document_late_validation_suite_alignment.py"
)
PROOF_INVENTORY_PATH = TEST_ROOT / "test_intraday_document_proof_suite_inventory.py"

SECTION_12_3_GUARDS = {
    "test_intraday_document_watchbot_execution_coverage.py",
    "test_intraday_validation_dual_section_coverage.py",
    "test_intraday_document_phase5_evidence_traceability.py",
    "test_intraday_document_watchbot_phase5_traceability.py",
}

WATCHBOT_EXECUTION_PRESETS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "rsi_ema_pullback_3m",
    "vwap_compression_breakout_15m",
    "orb_supercycle_trail_15m",
    "adaptive_exit_regime_15m",
    "higher_tf_adaptive_exit_regime_15m",
}


def test_watchbot_execution_section_keeps_phase5_traceability_chain() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    late_validation_text = LATE_VALIDATION_SUITE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    assert "### 12.3 watch-bot 실행 테스트" in doc_text

    for guard in SECTION_12_3_GUARDS:
        assert guard in doc_text, f"12.3 document missing {guard}"
        assert guard in phase_plan_text, f"12.3 phase-plan coverage missing {guard}"
        assert guard in late_validation_text, f"12.3 late-validation suite missing {guard}"
        assert guard in proof_inventory_text, f"12.3 proof inventory missing {guard}"


def test_watchbot_execution_representatives_stay_linked_to_phase5_traceability() -> None:
    watchbot_execution_text = WATCHBOT_EXECUTION_PATH.read_text(encoding="utf-8")
    phase5_traceability_text = PHASE5_TRACEABILITY_PATH.read_text(encoding="utf-8")

    for preset in WATCHBOT_EXECUTION_PRESETS:
        assert preset in watchbot_execution_text, (
            f"watch-bot execution coverage no longer references {preset}"
        )
        assert preset in phase5_traceability_text, (
            f"Phase 5 traceability no longer references {preset}"
        )
