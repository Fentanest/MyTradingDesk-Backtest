from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
PHASE_PLAN_COVERAGE_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_phase_and_validation_plan_coverage.py"
)
PROOF_INVENTORY_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_proof_suite_inventory.py"
)
WATCHBOT_EXECUTION_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_watchbot_execution_coverage.py"
)
WATCHBOT_PHASE5_TRACEABILITY_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_watchbot_phase5_traceability.py"
)

PHASE3_GUARDS = {
    "test_intraday_document_watchbot_execution_coverage.py",
    "test_intraday_validation_dual_section_coverage.py",
    "test_intraday_document_phase5_evidence_traceability.py",
    "test_intraday_document_watchbot_phase5_traceability.py",
    "test_intraday_document_phase3_watchbot_suite_alignment.py",
}

PHASE3_REPRESENTATIVE_PRESETS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "rsi_ema_pullback_3m",
    "vwap_compression_breakout_15m",
    "orb_supercycle_trail_15m",
    "adaptive_exit_regime_15m",
    "higher_tf_adaptive_exit_regime_15m",
}


def test_phase3_watchbot_suite_is_aligned() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    assert "## Phase 3. 워치봇 실행 상태 확장" in doc_text

    for guard in PHASE3_GUARDS:
        assert guard in doc_text, f"Phase 3 document missing {guard}"
        assert guard in phase_plan_text, f"Phase 3 phase-plan coverage missing {guard}"
        assert guard in proof_inventory_text, f"Phase 3 proof inventory missing {guard}"


def test_phase3_watchbot_representatives_stay_linked_across_guard_chain() -> None:
    watchbot_execution_text = WATCHBOT_EXECUTION_PATH.read_text(encoding="utf-8")
    watchbot_phase5_traceability_text = WATCHBOT_PHASE5_TRACEABILITY_PATH.read_text(
        encoding="utf-8"
    )

    for preset in PHASE3_REPRESENTATIVE_PRESETS:
        assert preset in watchbot_execution_text, (
            f"watch-bot execution coverage no longer references {preset}"
        )
        assert preset in watchbot_phase5_traceability_text, (
            f"watch-bot Phase 5 traceability no longer references {preset}"
        )
