from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEST_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"
RECOMMENDED_BUNDLE_COVERAGE_PATH = (
    TEST_ROOT / "test_intraday_document_recommended_bundle_coverage.py"
)
RECOMMENDED_BUNDLE_TRACEABILITY_PATH = (
    TEST_ROOT / "test_intraday_document_recommended_bundle_traceability.py"
)
PHASE5_EVIDENCE_TRACEABILITY_PATH = (
    TEST_ROOT / "test_intraday_document_phase5_evidence_traceability.py"
)
SMOKE_MANIFEST_PATH = TEST_ROOT / "test_intraday_document_smoke_manifest_coverage.py"
SMOKE_END_TO_END_PATH = TEST_ROOT / "test_intraday_document_smoke_set_end_to_end.py"
EXECUTED_EVIDENCE_PATH = (
    TEST_ROOT / "test_intraday_document_executed_evidence_coverage.py"
)
PHASE_PLAN_COVERAGE_PATH = (
    TEST_ROOT / "test_intraday_document_phase_and_validation_plan_coverage.py"
)
LATE_VALIDATION_SUITE_PATH = (
    TEST_ROOT / "test_intraday_document_late_validation_suite_alignment.py"
)

LATE_STAGE_REPRESENTATIVE_PRESETS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}

PHASE5_CORE_EVIDENCE_PRESETS = {
    "rsi_ema_pullback_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
}

REQUIRED_DOC_GUARDS = {
    "test_intraday_document_smoke_manifest_coverage.py",
    "test_intraday_document_smoke_set_end_to_end.py",
    "test_intraday_document_recommended_bundle_coverage.py",
    "test_intraday_document_recommended_bundle_traceability.py",
    "test_intraday_document_phase5_evidence_traceability.py",
    "test_intraday_document_executed_evidence_coverage.py",
}


def test_late_stage_document_sections_keep_representative_guard_chain() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    late_validation_text = LATE_VALIDATION_SUITE_PATH.read_text(encoding="utf-8")

    for heading in (
        "### 12.4 전략 Smoke 세트",
        "## Phase 5. 검증 및 회귀 방지",
        "## 14. 최종 권장 구현 묶음",
    ):
        assert heading in doc_text, f"document missing late-stage heading {heading}"

    for guard in REQUIRED_DOC_GUARDS:
        assert guard in doc_text, f"document missing late-stage guard {guard}"
        assert guard in phase_plan_text, f"phase-plan coverage missing {guard}"

    for guard in (
        "test_intraday_document_smoke_manifest_coverage.py",
        "test_intraday_document_smoke_set_end_to_end.py",
        "test_intraday_document_recommended_bundle_coverage.py",
        "test_intraday_document_recommended_bundle_traceability.py",
    ):
        assert guard in late_validation_text, f"late-validation suite missing {guard}"


def test_late_stage_representative_presets_stay_linked_across_smoke_phase5_and_recommendations() -> None:
    bundle_coverage_text = RECOMMENDED_BUNDLE_COVERAGE_PATH.read_text(encoding="utf-8")
    bundle_traceability_text = RECOMMENDED_BUNDLE_TRACEABILITY_PATH.read_text(encoding="utf-8")
    phase5_traceability_text = PHASE5_EVIDENCE_TRACEABILITY_PATH.read_text(encoding="utf-8")
    smoke_manifest_text = SMOKE_MANIFEST_PATH.read_text(encoding="utf-8")
    smoke_end_to_end_text = SMOKE_END_TO_END_PATH.read_text(encoding="utf-8")
    executed_evidence_text = EXECUTED_EVIDENCE_PATH.read_text(encoding="utf-8")

    for preset in LATE_STAGE_REPRESENTATIVE_PRESETS:
        assert preset in bundle_coverage_text, (
            f"recommended bundle coverage no longer references {preset}"
        )
        assert preset in bundle_traceability_text, (
            f"recommended bundle traceability no longer references {preset}"
        )
        assert preset in phase5_traceability_text, (
            f"phase5 evidence traceability no longer references {preset}"
        )
        assert preset in smoke_manifest_text, (
            f"smoke manifest coverage no longer references {preset}"
        )
        assert preset in smoke_end_to_end_text, (
            f"smoke end-to-end coverage no longer references {preset}"
        )
        assert preset in executed_evidence_text, (
            f"executed evidence coverage no longer references {preset}"
        )

    for preset in PHASE5_CORE_EVIDENCE_PRESETS:
        assert preset in phase5_traceability_text, (
            f"phase5 evidence traceability no longer references {preset}"
        )
        assert preset in executed_evidence_text, (
            f"executed evidence coverage no longer references {preset}"
        )
