from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"

REPRESENTATIVE_PRESETS = [
    "bb_volume_breakout_3m",
    "rsi_ema_pullback_3m",
    "opening_range_reclaim_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
]

PRIMITIVE_PROOF_TESTS = [
    "test_intraday_document_volume_spike_execution_surface.py",
    "test_intraday_document_opening_range_execution_surface.py",
    "test_intraday_document_time_window_guard_execution_surface.py",
    "test_intraday_document_macd_divergence_execution_surface.py",
    "test_intraday_document_secondary_divergence_execution_surface.py",
    "test_intraday_document_regime_execution_surface.py",
    "test_intraday_document_adaptive_exit_execution_surface.py",
]

STRATEGY_SECTION_PROOF_TESTS = [
    "test_intraday_document_strategy_section_execution_surface.py",
    "test_intraday_document_opening_range_strategy_section_execution_surface.py",
    "test_intraday_document_mid_strategy_sections_execution_surface.py",
    "test_intraday_document_macd_strategy_section_execution_surface.py",
    "test_intraday_document_remaining_strategy_sections_execution_surface.py",
]

EVIDENCE_ANCHORS = [
    "20260606T_doc_core_execute_r2/summary.json",
    "test_intraday_document_executed_evidence_coverage.py",
    "test_intraday_document_recommended_bundle_coverage.py",
]


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_traceability_chain() -> None:
    doc_text = _read(DOC_PATH)

    for preset in REPRESENTATIVE_PRESETS:
        assert preset in doc_text

    for test_name in PRIMITIVE_PROOF_TESTS:
        assert test_name in doc_text
        assert (REPO_ROOT / "apps/open-trading-api/backtester/tests" / test_name).exists()

    for test_name in STRATEGY_SECTION_PROOF_TESTS:
        assert test_name in doc_text
        assert (REPO_ROOT / "apps/open-trading-api/backtester/tests" / test_name).exists()

    for anchor in EVIDENCE_ANCHORS:
        assert anchor in doc_text
