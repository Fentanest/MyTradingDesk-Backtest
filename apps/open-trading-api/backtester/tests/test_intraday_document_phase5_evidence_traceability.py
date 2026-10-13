from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEST_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"
PHASE5_SUITE_PATH = TEST_ROOT / "test_intraday_document_phase5_regression_suite_alignment.py"
LATE_VALIDATION_SUITE_PATH = TEST_ROOT / "test_intraday_document_late_validation_suite_alignment.py"
WATCHBOT_EXECUTION_PATH = TEST_ROOT / "test_intraday_document_watchbot_execution_coverage.py"
SMOKE_MANIFEST_PATH = TEST_ROOT / "test_intraday_document_smoke_manifest_coverage.py"
SMOKE_END_TO_END_PATH = TEST_ROOT / "test_intraday_document_smoke_set_end_to_end.py"
EXECUTED_EVIDENCE_PATH = TEST_ROOT / "test_intraday_document_executed_evidence_coverage.py"
PHASE_PLAN_COVERAGE_PATH = TEST_ROOT / "test_intraday_document_phase_and_validation_plan_coverage.py"

PHASE5_GUARDS = {
    "test_intraday_document_indicator_unit_test_coverage.py",
    "test_intraday_document_builder_yaml_coverage.py",
    "test_intraday_document_smoke_manifest_coverage.py",
    "test_intraday_document_smoke_set_end_to_end.py",
    "test_intraday_document_watchbot_execution_coverage.py",
    "test_intraday_document_executed_evidence_coverage.py",
    "test_intraday_validation_dual_section_coverage.py",
    "test_intraday_document_phase5_evidence_traceability.py",
    "test_intraday_document_late_stage_representative_traceability.py",
    "test_intraday_document_late_stage_anchor_completeness.py",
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

SMOKE_PRESETS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}

EXECUTED_EVIDENCE_PRESETS = {
    "bb_volume_breakout_3m",
    "rsi_ema_pullback_3m",
    "opening_range_reclaim_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}

EXECUTED_EVIDENCE_ARTIFACT_TOKENS = {
    "20260606T_doc_core_execute_r2",
    "20260606T_doc_core_execute_r2__vs__20260606T_doc_core_execute.json",
    "summary.json",
}


def test_phase5_document_traceability_keeps_late_validation_and_evidence_chain() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase5_suite_text = PHASE5_SUITE_PATH.read_text(encoding="utf-8")
    late_validation_suite_text = LATE_VALIDATION_SUITE_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")

    assert "## Phase 5. 검증 및 회귀 방지" in doc_text

    for guard in PHASE5_GUARDS:
        assert guard in doc_text, f"Phase 5 document missing {guard}"
        assert guard in phase5_suite_text, f"Phase 5 suite missing {guard}"
        assert guard in phase_plan_text, f"Phase plan coverage missing {guard}"

    for guard in (
        "test_intraday_document_watchbot_execution_coverage.py",
        "test_intraday_validation_dual_section_coverage.py",
        "test_intraday_document_phase5_evidence_traceability.py",
        "test_intraday_document_watchbot_phase5_traceability.py",
        "test_intraday_document_smoke_manifest_coverage.py",
        "test_intraday_document_smoke_set_end_to_end.py",
    ):
        assert guard in late_validation_suite_text, (
            f"late validation suite missing {guard}"
        )


def test_phase5_supporting_guards_keep_expected_representative_presets_and_artifacts() -> None:
    watchbot_text = WATCHBOT_EXECUTION_PATH.read_text(encoding="utf-8")
    smoke_manifest_text = SMOKE_MANIFEST_PATH.read_text(encoding="utf-8")
    smoke_end_to_end_text = SMOKE_END_TO_END_PATH.read_text(encoding="utf-8")
    executed_evidence_text = EXECUTED_EVIDENCE_PATH.read_text(encoding="utf-8")

    for preset in WATCHBOT_EXECUTION_PRESETS:
        assert preset in watchbot_text, (
            f"watch-bot execution coverage no longer references {preset}"
        )

    for preset in SMOKE_PRESETS:
        assert preset in smoke_manifest_text, (
            f"smoke manifest coverage no longer references {preset}"
        )
        assert preset in smoke_end_to_end_text, (
            f"smoke end-to-end coverage no longer references {preset}"
        )

    for preset in EXECUTED_EVIDENCE_PRESETS:
        assert preset in executed_evidence_text, (
            f"executed evidence coverage no longer references {preset}"
        )

    for token in EXECUTED_EVIDENCE_ARTIFACT_TOKENS:
        assert token in executed_evidence_text or token in smoke_end_to_end_text, (
            f"phase5 evidence chain no longer references artifact token {token}"
        )
