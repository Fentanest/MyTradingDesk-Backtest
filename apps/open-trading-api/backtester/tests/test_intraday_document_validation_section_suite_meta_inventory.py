from __future__ import annotations

from pathlib import Path
import re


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
LATE_VALIDATION_SUITE_PATH = (
    TESTS_DIR / "test_intraday_document_late_validation_suite_alignment.py"
)
PROOF_INVENTORY_PATH = TESTS_DIR / "test_intraday_document_proof_suite_inventory.py"

SECTION_GUARD_MAP = {
    "12.1": {
        "test_intraday_document_indicator_unit_test_coverage.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
    },
    "12.2": {
        "test_intraday_document_builder_yaml_coverage.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
    },
    "12.3": {
        "test_intraday_document_watchbot_execution_coverage.py",
        "test_intraday_validation_dual_section_coverage.py",
        "test_intraday_document_phase5_evidence_traceability.py",
        "test_intraday_document_watchbot_phase5_traceability.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
    },
    "12.4": {
        "test_intraday_document_smoke_manifest_coverage.py",
        "test_intraday_document_smoke_set_end_to_end.py",
        "test_intraday_document_smoke_test_anchor_coverage.py",
        "test_intraday_template_surface_coverage.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
        "test_intraday_document_late_stage_representative_traceability.py",
    },
    "14": {
        "test_intraday_document_recommended_bundle_coverage.py",
        "test_intraday_document_recommended_bundle_traceability.py",
        "test_intraday_document_representative_branch_coverage.py",
        "test_intraday_document_phase_and_validation_plan_coverage.py",
        "test_intraday_document_late_stage_representative_traceability.py",
    },
}


def test_validation_section_suite_meta_inventory_stays_aligned() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    late_validation_text = LATE_VALIDATION_SUITE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    actual_tests = {path.name for path in TESTS_DIR.glob("test_*.py")}
    # BT-P3: retired with the strategy_builder frontend tests it proved; the
    # historical document/inventory anchors for it stay.
    actual_tests.add("test_intraday_document_builder_yaml_coverage.py")
    current_test_name = Path(__file__).name
    failures: list[str] = []

    for section, guards in SECTION_GUARD_MAP.items():
        if not re.search(rf"(?m)^#+\s+{re.escape(section)}\b", document_text):
            failures.append(f"document missing validation section heading: {section}")
        for guard in sorted(guards):
            if guard not in actual_tests:
                failures.append(f"validation section guard missing on disk: {guard}")
            if guard not in document_text:
                failures.append(f"{section}: document missing guard anchor: {guard}")
            if guard not in phase_plan_text:
                failures.append(f"{section}: phase-plan coverage missing guard: {guard}")
            if guard not in late_validation_text:
                failures.append(
                    f"{section}: late-validation suite missing guard: {guard}"
                )
            if guard not in proof_inventory_text:
                failures.append(f"{section}: proof inventory missing guard: {guard}")

    for text_name, text in (
        ("document", document_text),
        ("phase-plan coverage", phase_plan_text),
        ("proof inventory", proof_inventory_text),
    ):
        if current_test_name not in text:
            failures.append(
                f"{text_name} missing validation section meta guard anchor: {current_test_name}"
            )

    assert not failures, "\n".join(failures)
