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
PHASE5_REGRESSION_PATH = (
    TESTS_DIR / "test_intraday_document_phase5_regression_suite_alignment.py"
)
COMPLETION_AUDIT_PATH = (
    TESTS_DIR / "test_intraday_document_completion_audit_meta_inventory.py"
)
PROOF_INVENTORY_PATH = TESTS_DIR / "test_intraday_document_proof_suite_inventory.py"
PROOF_ANCHOR_INVENTORY_ALIGNMENT_PATH = (
    TESTS_DIR / "test_intraday_document_proof_anchor_inventory_alignment.py"
)
PHASE_SUITE_INVENTORY_ALIGNMENT_PATH = (
    TESTS_DIR / "test_intraday_document_phase_suite_anchor_inventory_alignment.py"
)

INVENTORY_AUDIT_GUARDS = {
    "test_intraday_document_inventory_audit_guard_alignment.py",
    "test_intraday_document_proof_suite_inventory.py",
    "test_intraday_document_proof_anchor_inventory_alignment.py",
    "test_intraday_document_phase_suite_anchor_inventory_alignment.py",
    "test_intraday_document_proof_anchor_file_existence.py",
    "test_intraday_document_inventory_guard_suite_alignment.py",
    "test_intraday_document_proof_inventory_document_exposure.py",
    "test_intraday_document_supporting_proof_inventory_document_exposure.py",
}

PHASE_SUITE_GUARDS = {
    "test_intraday_document_phase12_foundation_suite_alignment.py",
    "test_intraday_document_phase3_watchbot_suite_alignment.py",
    "test_intraday_document_phase4_surface_quality_suite_alignment.py",
    "test_intraday_document_phase5_regression_suite_alignment.py",
}


def test_inventory_audit_guards_stay_linked_in_phase5_completion_chain() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    phase5_regression_text = PHASE5_REGRESSION_PATH.read_text(encoding="utf-8")
    completion_audit_text = COMPLETION_AUDIT_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    proof_anchor_inventory_text = PROOF_ANCHOR_INVENTORY_ALIGNMENT_PATH.read_text(
        encoding="utf-8"
    )
    phase_suite_inventory_text = PHASE_SUITE_INVENTORY_ALIGNMENT_PATH.read_text(
        encoding="utf-8"
    )
    actual_tests = {path.name for path in TESTS_DIR.glob("test_*.py")}
    current_test_name = Path(__file__).name
    failures: list[str] = []

    for guard in sorted(INVENTORY_AUDIT_GUARDS):
        if guard not in actual_tests:
            failures.append(f"missing inventory-audit guard on disk: {guard}")
        if guard not in document_text:
            failures.append(f"document missing inventory-audit guard anchor: {guard}")
        if guard not in phase_plan_text:
            failures.append(f"phase-plan coverage missing inventory-audit guard: {guard}")
        if guard not in phase5_regression_text:
            failures.append(
                f"phase5 regression suite missing inventory-audit guard: {guard}"
            )
        if guard not in proof_inventory_text:
            failures.append(f"proof inventory missing inventory-audit guard: {guard}")

    if "test_intraday_document_proof_suite_inventory.py" not in proof_anchor_inventory_text:
        failures.append(
            "proof-anchor inventory alignment no longer references proof-suite inventory guard"
        )

    for guard in sorted(PHASE_SUITE_GUARDS):
        if guard not in phase_suite_inventory_text:
            failures.append(
                f"phase-suite inventory alignment missing phase-suite guard: {guard}"
            )

    for text_name, text in (
        ("document", document_text),
        ("phase-plan coverage", phase_plan_text),
        ("phase5 regression suite", phase5_regression_text),
        ("completion audit meta inventory", completion_audit_text),
        ("proof inventory", proof_inventory_text),
    ):
        if current_test_name not in text:
            failures.append(f"{text_name} missing inventory-audit guard anchor: {current_test_name}")

    assert not failures, "\n".join(failures)
