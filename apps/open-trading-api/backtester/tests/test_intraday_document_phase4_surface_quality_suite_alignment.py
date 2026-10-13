from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
PHASE_PLAN_TEST_PATH = (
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

REQUIRED_PHASE4_SURFACE_GUARDS = {
    "test_intraday_document_template_design_mapping.py",
    "test_intraday_document_core_surface_coverage.py",
    "test_intraday_template_surface_coverage.py",
    "test_intraday_surface_id_uniqueness.py",
    "test_intraday_watchbot_label_uniqueness.py",
    "test_intraday_template_name_uniqueness.py",
}


def test_phase4_surface_quality_suite_is_aligned() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_TEST_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    for test_name in REQUIRED_PHASE4_SURFACE_GUARDS:
        assert test_name in doc_text, f"Phase 4 doc proof anchor missing {test_name}"
        assert test_name in phase_plan_text, f"Phase 4 plan coverage missing {test_name}"
        assert test_name in proof_inventory_text, f"proof inventory missing {test_name}"
