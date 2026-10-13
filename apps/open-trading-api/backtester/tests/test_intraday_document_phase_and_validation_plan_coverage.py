from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)

DOCUMENT_PHASE_AND_PLAN_ANCHORS = {
    "## Phase 1. 기반 primitive 추가": {
        "test_intraday_document_primitive_plan_coverage.py",
        "test_intraday_document_missing_feature_gap_coverage.py",
        "test_intraday_document_phase12_foundation_suite_alignment.py",
    },
    "## Phase 2. 리스크/시간 규칙 확장": {
        "test_intraday_document_builder_yaml_coverage.py",
        "test_intraday_document_risk_and_watchbot_settings_coverage.py",
        "test_intraday_document_phase12_foundation_suite_alignment.py",
    },
    "## Phase 3. 워치봇 실행 상태 확장": {
        "test_intraday_document_watchbot_execution_coverage.py",
        "test_intraday_validation_dual_section_coverage.py",
        "test_intraday_document_phase5_evidence_traceability.py",
        "test_intraday_document_watchbot_phase5_traceability.py",
        "test_intraday_document_phase3_watchbot_suite_alignment.py",
    },
    "## Phase 4. 전략 preset 팩 제공": {
        "test_intraday_document_template_design_mapping.py",
        "test_intraday_document_core_surface_coverage.py",
        "test_intraday_template_surface_coverage.py",
        "test_intraday_surface_id_uniqueness.py",
        "test_intraday_watchbot_label_uniqueness.py",
        "test_intraday_template_name_uniqueness.py",
        "test_intraday_document_phase4_surface_quality_suite_alignment.py",
    },
    "## Phase 5. 검증 및 회귀 방지": {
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
        "test_intraday_document_phase5_regression_suite_alignment.py",
        "test_intraday_document_phase_and_section_suite_meta_inventory.py",
        "test_intraday_document_validation_section_suite_meta_inventory.py",
        "test_intraday_document_completion_audit_meta_inventory.py",
        "test_intraday_document_inventory_audit_guard_alignment.py",
        "test_intraday_document_inventory_guard_suite_alignment.py",
        "test_intraday_document_proof_inventory_document_exposure.py",
        "test_intraday_document_supporting_proof_inventory_document_exposure.py",
        "test_intraday_document_proof_suite_inventory.py",
        "test_intraday_document_proof_anchor_inventory_alignment.py",
        "test_intraday_document_phase_suite_anchor_inventory_alignment.py",
        "test_intraday_document_proof_anchor_file_existence.py",
        "test_intraday_document_phase5_supporting_proof_suite_alignment.py",
        "test_intraday_document_phase5_document_proof_suite_alignment.py",
        "test_intraday_branch_family_coverage.py",
        "test_intraday_execution_manifest.py",
        "test_intraday_higher_tf_baseline_family_coverage.py",
        "test_intraday_higher_tf_alias_root_coverage.py",
        "test_intraday_variant_alias_root_coverage.py",
        "test_intraday_strategy_surface_coverage.py",
        "test_intraday_surface_id_uniqueness.py",
        "test_intraday_template_metadata_coverage.py",
        "test_intraday_template_name_uniqueness.py",
        "test_intraday_template_surface_coverage.py",
        "test_intraday_timeframe_consistency.py",
        "test_intraday_validation_matrix_coverage.py",
        "test_intraday_watchbot_label_uniqueness.py",
        "test_watchbot_invariant_runner.py",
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
        "test_intraday_document_alias_mapping.py",
        "test_intraday_document_common_operational_requirements_mapping.py",
        "test_intraday_document_compatibility_and_completed_bar_coverage.py",
        "test_intraday_document_late_validation_suite_alignment.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
        "test_intraday_document_primitive_execution_surface_suite_alignment.py",
        "test_intraday_document_risk_judgment_alignment.py",
        "test_intraday_document_section_13_to_14_traceability.py",
        "test_intraday_document_shared_meaning_and_primitive_design_coverage.py",
        "test_intraday_document_smoke_test_anchor_coverage.py",
        "test_intraday_document_status_snapshot_alignment.py",
        "test_intraday_document_strategy_idea_mapping.py",
        "test_intraday_document_strategy_section_suite_alignment.py",
        "test_intraday_document_timeframe_and_core_indicator_coverage.py",
        "test_intraday_document_traceability_chain.py",
        "test_intraday_document_watchbot_frontend_codegen_plan_coverage.py",
    },
    "### 12.1 지표 단위 테스트": {
        "test_intraday_document_indicator_unit_test_coverage.py",
    },
    "### 12.2 YAML / Builder 정합성 테스트": {
        "test_intraday_document_builder_yaml_coverage.py",
    },
    "### 12.3 watch-bot 실행 테스트": {
        "test_intraday_document_watchbot_execution_coverage.py",
        "test_intraday_validation_dual_section_coverage.py",
        "test_intraday_document_phase5_evidence_traceability.py",
        "test_intraday_document_watchbot_phase5_traceability.py",
    },
    "### 12.4 전략 Smoke 세트": {
        "test_intraday_document_smoke_manifest_coverage.py",
        "test_intraday_document_smoke_set_end_to_end.py",
        "test_intraday_template_surface_coverage.py",
        "test_intraday_document_late_stage_representative_traceability.py",
    },
    "## 14. 최종 권장 구현 묶음": {
        "test_intraday_document_recommended_bundle_coverage.py",
        "test_intraday_document_representative_branch_coverage.py",
        "test_intraday_document_recommended_bundle_traceability.py",
        "test_intraday_document_late_stage_representative_traceability.py",
    },
}


def test_document_phases_and_validation_plan_sections_have_expected_proof_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for section_heading, anchors in DOCUMENT_PHASE_AND_PLAN_ANCHORS.items():
        if section_heading not in document_text:
            failures.append(f"document missing section heading: {section_heading}")
        for anchor in sorted(anchors):
            if anchor not in document_text:
                failures.append(
                    f"{section_heading}: missing expected proof anchor in document: {anchor}"
                )

    assert not failures, "\n".join(failures)
