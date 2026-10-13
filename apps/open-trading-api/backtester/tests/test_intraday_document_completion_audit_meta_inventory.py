from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
TESTS_DIR = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
PHASE_PLAN_COVERAGE_PATH = (
    TESTS_DIR / "test_intraday_document_phase_and_validation_plan_coverage.py"
)
PHASE_AND_SECTION_META_PATH = (
    TESTS_DIR / "test_intraday_document_phase_and_section_suite_meta_inventory.py"
)
VALIDATION_SECTION_META_PATH = (
    TESTS_DIR / "test_intraday_document_validation_section_suite_meta_inventory.py"
)
PHASE5_REGRESSION_PATH = (
    TESTS_DIR / "test_intraday_document_phase5_regression_suite_alignment.py"
)
LATE_STAGE_COMPLETENESS_PATH = (
    TESTS_DIR / "test_intraday_document_late_stage_anchor_completeness.py"
)
PROOF_INVENTORY_PATH = TESTS_DIR / "test_intraday_document_proof_suite_inventory.py"

PHASE_SUITE_GUARDS = {
    "test_intraday_document_phase12_foundation_suite_alignment.py",
    "test_intraday_document_phase3_watchbot_suite_alignment.py",
    "test_intraday_document_phase4_surface_quality_suite_alignment.py",
    "test_intraday_document_phase5_regression_suite_alignment.py",
}

SECTION_META_GUARDS = {
    "test_intraday_document_phase_suite_anchor_inventory_alignment.py",
    "test_intraday_document_proof_anchor_file_existence.py",
    "test_intraday_document_proof_anchor_inventory_alignment.py",
    "test_intraday_document_phase_and_section_suite_meta_inventory.py",
    "test_intraday_document_validation_section_suite_meta_inventory.py",
    "test_intraday_document_phase5_supporting_proof_suite_alignment.py",
    "test_intraday_document_phase5_document_proof_suite_alignment.py",
    "test_intraday_document_inventory_audit_guard_alignment.py",
    "test_intraday_document_inventory_guard_suite_alignment.py",
    "test_intraday_document_proof_inventory_document_exposure.py",
    "test_intraday_document_supporting_proof_inventory_document_exposure.py",
}


def test_completion_audit_meta_inventory_stays_aligned() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    phase_and_section_text = PHASE_AND_SECTION_META_PATH.read_text(encoding="utf-8")
    validation_section_text = VALIDATION_SECTION_META_PATH.read_text(encoding="utf-8")
    phase5_regression_text = PHASE5_REGRESSION_PATH.read_text(encoding="utf-8")
    late_stage_completeness_text = LATE_STAGE_COMPLETENESS_PATH.read_text(
        encoding="utf-8"
    )
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    actual_tests = {path.name for path in TESTS_DIR.glob("test_*.py")}
    current_test_name = Path(__file__).name
    failures: list[str] = []

    for test_name in sorted(PHASE_SUITE_GUARDS):
        if test_name not in actual_tests:
            failures.append(f"missing phase-suite guard on disk: {test_name}")
        if test_name not in phase_and_section_text:
            failures.append(
                f"phase-and-section meta inventory missing phase-suite guard: {test_name}"
            )

    for test_name in sorted(SECTION_META_GUARDS):
        if test_name not in actual_tests:
            failures.append(f"missing section-meta guard on disk: {test_name}")
        if test_name not in document_text:
            failures.append(f"document missing section-meta audit anchor: {test_name}")
        if test_name not in phase_plan_text:
            failures.append(
                f"phase-plan coverage missing section-meta audit anchor: {test_name}"
            )
        if test_name not in proof_inventory_text:
            failures.append(f"proof inventory missing section-meta audit guard: {test_name}")

    if "test_intraday_document_validation_section_suite_meta_inventory.py" not in (
        phase_and_section_text
    ):
        failures.append(
            "phase-and-section meta inventory no longer references validation-section meta guard"
        )

    for token in ("12.1", "12.2", "12.3", "12.4", "14"):
        if token not in validation_section_text:
            failures.append(
                f"validation-section meta inventory missing section token: {token}"
            )

    for text_name, text in (
        ("document", document_text),
        ("phase-plan coverage", phase_plan_text),
        ("phase5 regression suite", phase5_regression_text),
        ("late-stage anchor completeness", late_stage_completeness_text),
        ("proof inventory", proof_inventory_text),
    ):
        if current_test_name not in text:
            failures.append(f"{text_name} missing completion-audit meta guard: {current_test_name}")

    assert not failures, "\n".join(failures)
