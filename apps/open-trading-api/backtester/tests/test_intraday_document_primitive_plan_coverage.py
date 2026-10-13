from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
OPEN_TRADING_API_ROOT = REPO_ROOT / "apps" / "open-trading-api"

CATALOG_PATHS = [
    OPEN_TRADING_API_ROOT / "backtester" / "kis_backtest" / "core" / "indicator.py",
    OPEN_TRADING_API_ROOT / "strategy_builder" / "frontend" / "src" / "lib" / "builder" / "constants.ts",
    OPEN_TRADING_API_ROOT / "backtester" / "kis_backtest" / "codegen" / "validator.py",
]
RUNTIME_AND_CODEGEN_PATHS = [
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "strategy.rs",
    OPEN_TRADING_API_ROOT / "backtester" / "kis_backtest" / "codegen" / "generator.py",
]

DOCUMENT_SECTION_51_PRIMITIVE_IDS = {
    "volume_ratio",
    "opening_range",
    "time_window_guard",
    "rsi_regime",
    "supercycle_regime",
    "macd_divergence",
    "adaptive_exit",
}


def _read_all(paths: list[Path]) -> str:
    return "\n".join(path.read_text(encoding="utf-8") for path in paths)


def test_document_section_51_primitives_exist_across_catalog_and_runtime_paths() -> None:
    catalog_text = _read_all(CATALOG_PATHS)
    runtime_text = _read_all(RUNTIME_AND_CODEGEN_PATHS)

    missing_catalog = sorted(
        primitive_id
        for primitive_id in DOCUMENT_SECTION_51_PRIMITIVE_IDS
        if primitive_id not in catalog_text
    )
    missing_runtime = sorted(
        primitive_id
        for primitive_id in DOCUMENT_SECTION_51_PRIMITIVE_IDS
        if primitive_id not in runtime_text
    )

    assert not missing_catalog, (
        f"document section 5.1 primitive ids missing from catalog paths: {missing_catalog}"
    )
    assert not missing_runtime, (
        f"document section 5.1 primitive ids missing from runtime/codegen paths: {missing_runtime}"
    )
