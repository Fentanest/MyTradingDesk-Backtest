from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = REPO_ROOT / "apps/open-trading-api/backtester/tests"
BRANCH_COVERAGE_PATH = TESTS_DIR / "test_intraday_document_representative_higher_tf_branch_coverage.py"
SURFACE_COVERAGE_PATH = TESTS_DIR / "test_intraday_document_representative_higher_tf_surface_coverage.py"

EXPECTED_PROOF_ANCHORS = {
    "test_intraday_higher_tf_baseline_family_coverage.py",
    "test_intraday_document_representative_higher_tf_branch_coverage.py",
    "test_intraday_document_representative_higher_tf_surface_coverage.py",
}

EXPECTED_HIGHER_TF_REPRESENTATIVES = {
    "higher_tf_bb_volume_breakout_3m",
    "higher_tf_rsi_ema_pullback_3m",
    "higher_tf_orb_reclaim_3m",
    "higher_tf_macd_bull_divergence_3m",
    "higher_tf_vwap_compression_breakout_15m",
    "higher_tf_ma20_stoch_pullback_15m",
    "higher_tf_orb_supercycle_trail_15m",
}


def test_document_13_4_higher_tf_anchors_trace_to_guard_tests() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    branch_test_text = BRANCH_COVERAGE_PATH.read_text(encoding="utf-8")
    surface_test_text = SURFACE_COVERAGE_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    if "### 13.4 상위 타임프레임 필터는 독립 전략 2회 계산 방식보다 indicator 참조형이 낫다" not in document_text:
        failures.append("document missing section 13.4 heading")

    for anchor in sorted(EXPECTED_PROOF_ANCHORS):
        if anchor not in document_text:
            failures.append(f"document 13.4 missing proof anchor: {anchor}")

    for preset_id in sorted(EXPECTED_HIGHER_TF_REPRESENTATIVES):
        if preset_id not in document_text:
            failures.append(f"document 13.4 missing representative higher_tf preset: {preset_id}")
        if preset_id not in branch_test_text:
            failures.append(f"branch coverage guard missing representative higher_tf preset: {preset_id}")
        if preset_id not in surface_test_text:
            failures.append(f"surface coverage guard missing representative higher_tf preset: {preset_id}")

    assert not failures, "\n".join(failures)
