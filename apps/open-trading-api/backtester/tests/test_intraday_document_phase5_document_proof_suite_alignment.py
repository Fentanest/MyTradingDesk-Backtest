from __future__ import annotations

import re
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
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

PHASE5_DOCUMENT_PROOFS = {
    "test_intraday_document_adaptive_exit_execution_surface.py",
    "test_intraday_document_core_coverage.py",
    "test_intraday_document_core_surface_coverage.py",
    "test_intraday_document_higher_tf_anchor_traceability.py",
    "test_intraday_document_macd_divergence_execution_surface.py",
    "test_intraday_document_macd_strategy_section_execution_surface.py",
    "test_intraday_document_mid_strategy_sections_execution_surface.py",
    "test_intraday_document_missing_feature_gap_coverage.py",
    "test_intraday_document_opening_range_execution_surface.py",
    "test_intraday_document_opening_range_strategy_section_execution_surface.py",
    "test_intraday_document_phase12_foundation_suite_alignment.py",
    "test_intraday_document_phase3_watchbot_suite_alignment.py",
    "test_intraday_document_phase4_surface_quality_suite_alignment.py",
    "test_intraday_document_primitive_plan_coverage.py",
    "test_intraday_document_recommended_bundle_coverage.py",
    "test_intraday_document_recommended_bundle_to_higher_tf_traceability.py",
    "test_intraday_document_recommended_bundle_traceability.py",
    "test_intraday_document_regime_execution_surface.py",
    "test_intraday_document_remaining_strategy_sections_execution_surface.py",
    "test_intraday_document_representative_branch_coverage.py",
    "test_intraday_document_representative_higher_tf_branch_coverage.py",
    "test_intraday_document_representative_higher_tf_surface_coverage.py",
    "test_intraday_document_representative_root_to_higher_tf_mapping.py",
    "test_intraday_document_risk_and_watchbot_settings_coverage.py",
    "test_intraday_document_secondary_divergence_execution_surface.py",
    "test_intraday_document_strategy_section_execution_surface.py",
    "test_intraday_document_template_design_mapping.py",
    "test_intraday_document_time_window_guard_execution_surface.py",
    "test_intraday_document_volume_spike_execution_surface.py",
    "test_intraday_document_volume_spike_helper_alignment.py",
    "test_intraday_document_watchbot_phase5_traceability.py",
}


def _phase5_body(text: str) -> str:
    match = re.search(r"## Phase 5\. 검증 및 회귀 방지(?P<body>.*?)(?:\n## |\Z)", text, re.S)
    assert match, "document missing Phase 5 section"
    return match.group("body")


def test_phase5_document_proof_suite_is_exposed_and_tracked() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    phase5_body = _phase5_body(document_text)
    current_test_name = Path(__file__).name
    failures: list[str] = []

    for test_name in sorted(PHASE5_DOCUMENT_PROOFS):
        if test_name not in phase5_body:
            failures.append(f"Phase 5 document body missing document proof: {test_name}")
        if test_name not in phase_plan_text:
            failures.append(f"phase-plan coverage missing document proof: {test_name}")
        if test_name not in proof_inventory_text:
            failures.append(f"proof inventory missing document proof: {test_name}")

    for text_name, text in (
        ("document", document_text),
        ("phase-plan coverage", phase_plan_text),
        ("proof inventory", proof_inventory_text),
    ):
        if current_test_name not in text:
            failures.append(f"{text_name} missing document-proof suite guard: {current_test_name}")

    assert not failures, "\n".join(failures)
