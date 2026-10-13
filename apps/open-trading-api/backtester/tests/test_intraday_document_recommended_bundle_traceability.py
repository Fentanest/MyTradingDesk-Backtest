from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
RECOMMENDED_BUNDLE_COVERAGE_PATH = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_recommended_bundle_coverage.py"
)
REPRESENTATIVE_BRANCH_COVERAGE_PATH = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_representative_branch_coverage.py"
)

EXPECTED_PROOF_ANCHORS = {
    "test_intraday_document_recommended_bundle_coverage.py",
    "test_intraday_document_representative_branch_coverage.py",
}

EXPECTED_RECOMMENDED_PRESETS = {
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}


def test_document_section_14_recommended_bundle_traces_to_guard_tests() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    bundle_test_text = RECOMMENDED_BUNDLE_COVERAGE_PATH.read_text(encoding="utf-8")
    branch_test_text = REPRESENTATIVE_BRANCH_COVERAGE_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    if "## 14. 최종 권장 구현 묶음" not in document_text:
        failures.append("document missing section 14 heading")

    for anchor in sorted(EXPECTED_PROOF_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document section 14 missing proof anchor: {anchor}")

    for preset_id in sorted(EXPECTED_RECOMMENDED_PRESETS):
        if preset_id not in document_text:
            failures.append(f"document section 14 missing recommended preset id: {preset_id}")
        if preset_id not in bundle_test_text:
            failures.append(f"recommended bundle guard missing preset id: {preset_id}")
        if preset_id not in branch_test_text:
            failures.append(f"representative branch guard missing preset id: {preset_id}")

    assert not failures, "\n".join(failures)
