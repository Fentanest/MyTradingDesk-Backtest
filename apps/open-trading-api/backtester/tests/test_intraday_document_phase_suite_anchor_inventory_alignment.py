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

PHASE_SUITE_GUARDS = {
    "test_intraday_document_phase12_foundation_suite_alignment.py": (
        "## Phase 1. 기반 primitive 추가",
        "## Phase 2. 리스크/시간 규칙 확장",
    ),
    "test_intraday_document_phase3_watchbot_suite_alignment.py": (
        "## Phase 3. 워치봇 실행 상태 확장",
    ),
    "test_intraday_document_phase4_surface_quality_suite_alignment.py": (
        "## Phase 4. 전략 preset 팩 제공",
    ),
    "test_intraday_document_phase5_regression_suite_alignment.py": (
        "## Phase 5. 검증 및 회귀 방지",
    ),
}


def test_phase_suite_guards_are_present_in_document_phase_plan_and_inventory() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    for guard, headings in PHASE_SUITE_GUARDS.items():
        assert guard in doc_text, f"document missing phase-suite guard {guard}"
        assert guard in phase_plan_text, f"phase-plan coverage missing phase-suite guard {guard}"
        assert guard in proof_inventory_text, f"proof inventory missing phase-suite guard {guard}"
        for heading in headings:
            assert heading in doc_text, f"document missing expected heading {heading} for {guard}"
