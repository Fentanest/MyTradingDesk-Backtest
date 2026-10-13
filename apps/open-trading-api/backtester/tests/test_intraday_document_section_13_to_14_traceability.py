from pathlib import Path
import re


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEST_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

SECTION_MARKERS = ["13.1", "13.2", "13.3", "13.4", "14"]
DOC_PROOF_ANCHORS = [
    "test_intraday_document_risk_judgment_alignment.py",
    "test_intraday_document_representative_branch_coverage.py",
    "test_intraday_document_recommended_bundle_traceability.py",
    "test_intraday_document_representative_root_to_higher_tf_mapping.py",
    "test_intraday_document_higher_tf_anchor_traceability.py",
    "test_intraday_document_recommended_bundle_to_higher_tf_traceability.py",
]
DOC_REPRESENTATIVE_TOKENS = [
    "macd_bull_divergence_3m",
    "rsi_bull_divergence_3m",
    "stoch_bull_divergence_3m",
    "bb_volume_psar_supercycle_3m",
    "ma20_stoch_psar_supercycle_15m",
    "bb_volume_breakout_3m",
    "opening_range_reclaim_3m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
    "higher_tf_bb_volume_breakout_3m",
    "higher_tf_orb_reclaim_3m",
    "higher_tf_macd_bull_divergence_3m",
    "higher_tf_vwap_compression_breakout_15m",
    "higher_tf_ma20_stoch_pullback_15m",
    "higher_tf_orb_supercycle_trail_15m",
]
SUPPORTING_GUARD_EXPECTATIONS = {
    "test_intraday_document_risk_judgment_alignment.py": [
        "macd_bull_divergence_3m",
        "rsi_bull_divergence_3m",
        "stoch_bull_divergence_3m",
        "bb_volume_psar_supercycle_3m",
        "ma20_stoch_psar_supercycle_15m",
    ],
    "test_intraday_document_representative_branch_coverage.py": [
        "bb_volume_breakout_3m",
        "opening_range_reclaim_3m",
        "ma20_stoch_pullback_15m",
        "orb_supercycle_trail_15m",
    ],
    "test_intraday_document_recommended_bundle_traceability.py": [
        "bb_volume_breakout_3m",
        "opening_range_reclaim_3m",
        "ma20_stoch_pullback_15m",
        "orb_supercycle_trail_15m",
    ],
    "test_intraday_document_representative_root_to_higher_tf_mapping.py": [
        "bb_volume_breakout_3m",
        "opening_range_reclaim_3m",
        "ma20_stoch_pullback_15m",
        "orb_supercycle_trail_15m",
        "higher_tf_bb_volume_breakout_3m",
        "higher_tf_orb_reclaim_3m",
        "higher_tf_ma20_stoch_pullback_15m",
        "higher_tf_orb_supercycle_trail_15m",
    ],
    "test_intraday_document_higher_tf_anchor_traceability.py": [
        "higher_tf_bb_volume_breakout_3m",
        "higher_tf_orb_reclaim_3m",
        "higher_tf_macd_bull_divergence_3m",
        "higher_tf_vwap_compression_breakout_15m",
        "higher_tf_ma20_stoch_pullback_15m",
        "higher_tf_orb_supercycle_trail_15m",
    ],
    "test_intraday_document_recommended_bundle_to_higher_tf_traceability.py": [
        "bb_volume_breakout_3m",
        "opening_range_reclaim_3m",
        "ma20_stoch_pullback_15m",
        "orb_supercycle_trail_15m",
        "higher_tf_bb_volume_breakout_3m",
        "higher_tf_orb_reclaim_3m",
        "higher_tf_ma20_stoch_pullback_15m",
        "higher_tf_orb_supercycle_trail_15m",
    ],
}


def test_document_sections_13_and_14_keep_traceability_markers() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")

    for marker in SECTION_MARKERS:
        assert re.search(rf"(?m)^#+\s+{re.escape(marker)}\b", doc_text), (
            f"implementation plan is missing section marker {marker}"
        )

    for anchor in DOC_PROOF_ANCHORS:
        assert anchor in doc_text, f"implementation plan no longer references {anchor}"

    for token in DOC_REPRESENTATIVE_TOKENS:
        assert token in doc_text, f"implementation plan no longer references {token}"



def test_section_13_to_14_traceability_supporting_guards_stay_aligned() -> None:
    for file_name, expected_tokens in SUPPORTING_GUARD_EXPECTATIONS.items():
        text = (TEST_ROOT / file_name).read_text(encoding="utf-8")
        for token in expected_tokens:
            assert token in text, f"{file_name} no longer references {token}"
