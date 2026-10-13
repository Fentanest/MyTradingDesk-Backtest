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

PHASE5_SUPPORTING_PROOFS = {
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
}


def _phase5_body(text: str) -> str:
    match = re.search(r"## Phase 5\. 검증 및 회귀 방지(?P<body>.*?)(?:\n## |\Z)", text, re.S)
    assert match, "document missing Phase 5 section"
    return match.group("body")


def test_phase5_supporting_proof_suite_is_exposed_and_tracked() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    phase_plan_text = PHASE_PLAN_COVERAGE_PATH.read_text(encoding="utf-8")
    proof_inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    phase5_body = _phase5_body(document_text)
    current_test_name = Path(__file__).name
    failures: list[str] = []

    for test_name in sorted(PHASE5_SUPPORTING_PROOFS):
        if test_name not in phase5_body:
            failures.append(f"Phase 5 document body missing supporting proof: {test_name}")
        if test_name not in phase_plan_text:
            failures.append(f"phase-plan coverage missing supporting proof: {test_name}")
        if test_name not in proof_inventory_text:
            failures.append(f"proof inventory missing supporting proof: {test_name}")

    for text_name, text in (
        ("document", document_text),
        ("phase-plan coverage", phase_plan_text),
        ("proof inventory", proof_inventory_text),
    ):
        if current_test_name not in text:
            failures.append(f"{text_name} missing supporting-proof suite guard: {current_test_name}")

    assert not failures, "\n".join(failures)
