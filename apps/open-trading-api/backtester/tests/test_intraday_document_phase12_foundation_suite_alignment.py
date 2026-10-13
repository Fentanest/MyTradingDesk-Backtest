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
PHASE1_GUARD_PATHS = [
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_primitive_plan_coverage.py",
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_missing_feature_gap_coverage.py",
]
PHASE2_GUARD_PATHS = [
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_builder_yaml_coverage.py",
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_risk_and_watchbot_settings_coverage.py",
]

PHASE1_GUARDS = {
    "test_intraday_document_primitive_plan_coverage.py",
    "test_intraday_document_missing_feature_gap_coverage.py",
    "test_intraday_document_phase12_foundation_suite_alignment.py",
}

PHASE2_GUARDS = {
    "test_intraday_document_builder_yaml_coverage.py",
    "test_intraday_document_risk_and_watchbot_settings_coverage.py",
    "test_intraday_document_phase12_foundation_suite_alignment.py",
}

FOUNDATION_TOKENS = {
    "volume_ratio",
    "opening_range",
    "time_window_guard",
    "rsi_regime",
    "supercycle_regime",
    "macd_divergence",
    "adaptive_exit",
    "stop_loss",
    "take_profit",
    "trailing_stop",
    "forceExitAtHhmm",
    "allowEntryAfterHhmm",
}


def test_phase12_foundation_suite_is_aligned() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    assert "## Phase 1. 기반 primitive 추가" in doc_text
    assert "## Phase 2. 리스크/시간 규칙 확장" in doc_text

    for guard in PHASE1_GUARDS | PHASE2_GUARDS:
        assert guard in doc_text, f"foundation document missing {guard}"
        assert guard in phase_plan_text, f"foundation phase-plan coverage missing {guard}"
        assert guard in proof_inventory_text, f"foundation proof inventory missing {guard}"


def test_phase12_foundation_guards_keep_core_tokens() -> None:
    sources = "\n".join(path.read_text(encoding="utf-8") for path in PHASE1_GUARD_PATHS + PHASE2_GUARD_PATHS)

    for token in sorted(FOUNDATION_TOKENS):
        assert token in sources, f"foundation guard sources no longer reference {token}"
