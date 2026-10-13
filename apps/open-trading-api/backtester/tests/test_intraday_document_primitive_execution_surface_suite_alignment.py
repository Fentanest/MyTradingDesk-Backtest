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
    "6.1": {
        "tokens": ["volume_spike"],
        "guards": [
            "test_intraday_document_volume_spike_helper_alignment.py",
            "test_intraday_document_volume_spike_execution_surface.py",
        ],
    },
    "6.2": {
        "tokens": ["opening_range", "time_window_guard"],
        "guards": [
            "test_intraday_document_opening_range_execution_surface.py",
            "test_intraday_document_time_window_guard_execution_surface.py",
        ],
    },
    "6.3": {
        "tokens": ["macd_divergence", "rsi_divergence", "stochastic_divergence"],
        "guards": [
            "test_intraday_document_macd_divergence_execution_surface.py",
            "test_intraday_document_secondary_divergence_execution_surface.py",
        ],
    },
    "6.4": {
        "tokens": ["rsi_regime", "supercycle_regime"],
        "guards": [
            "test_intraday_document_regime_execution_surface.py",
        ],
    },
    "6.5": {
        "tokens": ["adaptive_exit"],
        "guards": [
            "test_intraday_document_adaptive_exit_execution_surface.py",
        ],
    },
}


def test_document_primitive_sections_keep_execution_surface_guard_links() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")

    for section, meta in SECTION_GUARD_MAP.items():
        assert re.search(rf"(?m)^#+\s+{re.escape(section)}\b", doc_text), (
            f"implementation plan is missing primitive section {section}"
        )
        for token in meta["tokens"]:
            assert token in doc_text, (
                f"implementation plan no longer references primitive token {token}"
            )
        for guard in meta["guards"]:
            assert guard in doc_text, (
                f"implementation plan no longer references proof guard {guard}"
            )



def test_primitive_execution_surface_guards_and_inventory_cover_the_full_suite() -> None:
    inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")

    for section, meta in SECTION_GUARD_MAP.items():
        combined_guard_text = "\n".join(
            (TEST_ROOT / guard).read_text(encoding="utf-8")
            for guard in meta["guards"]
        )
        for guard in meta["guards"]:
            assert guard in inventory_text, (
                f"proof-suite inventory no longer references {guard} for {section}"
            )
        for token in meta["tokens"]:
            assert token in combined_guard_text, (
                f"section {section} execution guards no longer reference {token}"
            )
