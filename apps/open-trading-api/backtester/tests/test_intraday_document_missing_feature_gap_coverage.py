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

DOCUMENT_SECTION_4_IMPLEMENTED_FEATURE_GROUPS = {
    "4.1_volume_relative": {"volume_ratio"},
    "4.2_opening_range_and_time_window": {"opening_range", "time_window_guard"},
    "4.3_divergence": {"macd_divergence"},
    "4.4_exit_override_and_regime_switch": {"adaptive_exit", "supercycle_regime"},
    "4.5_mtf_filter": {"higher_tf_rsi_regime"},
}


def _read_all(paths: list[Path]) -> str:
    return "\n".join(path.read_text(encoding="utf-8") for path in paths)


def test_document_section_4_missing_feature_groups_are_now_implemented_across_shared_paths() -> None:
    catalog_text = _read_all(CATALOG_PATHS)
    runtime_text = _read_all(RUNTIME_AND_CODEGEN_PATHS)
    failures: list[str] = []

    for group_name, tokens in DOCUMENT_SECTION_4_IMPLEMENTED_FEATURE_GROUPS.items():
        missing_catalog = sorted(token for token in tokens if token not in catalog_text)
        missing_runtime = sorted(token for token in tokens if token not in runtime_text)
        if missing_catalog:
            failures.append(
                f"{group_name}: missing catalog/shared builder anchors {missing_catalog}"
            )
        if missing_runtime:
            failures.append(
                f"{group_name}: missing runtime/codegen anchors {missing_runtime}"
            )

    assert not failures, "\n".join(failures)
