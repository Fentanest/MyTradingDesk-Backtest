from pathlib import Path
import re


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEST_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester" / "tests"
PROOF_INVENTORY_PATH = TEST_ROOT / "test_intraday_document_proof_suite_inventory.py"

SECTION_GUARD_MAP = {
    "7.1": {
        "preset": "bb_volume_breakout_3m",
        "guard": "test_intraday_document_strategy_section_execution_surface.py",
    },
    "7.2": {
        "preset": "rsi_ema_pullback_3m",
        "guard": "test_intraday_document_mid_strategy_sections_execution_surface.py",
    },
    "7.3": {
        "preset": "opening_range_reclaim_3m",
        "guard": "test_intraday_document_opening_range_strategy_section_execution_surface.py",
    },
    "7.4": {
        "preset": "macd_bull_divergence_3m",
        "guard": "test_intraday_document_macd_strategy_section_execution_surface.py",
    },
    "7.5": {
        "preset": "vwap_compression_breakout_15m",
        "guard": "test_intraday_document_mid_strategy_sections_execution_surface.py",
    },
    "7.6": {
        "preset": "ma20_stoch_pullback_15m",
        "guard": "test_intraday_document_remaining_strategy_sections_execution_surface.py",
    },
    "7.7": {
        "preset": "orb_supercycle_trail_15m",
        "guard": "test_intraday_document_remaining_strategy_sections_execution_surface.py",
    },
}


def test_document_strategy_sections_keep_guard_links() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")

    for section, meta in SECTION_GUARD_MAP.items():
        assert re.search(rf"(?m)^#+\s+{re.escape(section)}\b", doc_text), (
            f"implementation plan is missing strategy section {section}"
        )
        assert meta["preset"] in doc_text, (
            f"implementation plan no longer references representative preset {meta['preset']}"
        )
        assert meta["guard"] in doc_text, (
            f"implementation plan no longer references proof guard {meta['guard']}"
        )



def test_strategy_section_guards_and_inventory_cover_the_full_suite() -> None:
    inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    unique_guards = {meta["guard"] for meta in SECTION_GUARD_MAP.values()}
    for guard in unique_guards:
        guard_text = (TEST_ROOT / guard).read_text(encoding="utf-8")
        assert guard in inventory_text, f"proof-suite inventory no longer references {guard}"

        covered_presets = {
            meta["preset"]
            for meta in SECTION_GUARD_MAP.values()
            if meta["guard"] == guard
        }
        for preset in covered_presets:
            assert preset in guard_text, f"{guard} no longer references {preset}"
