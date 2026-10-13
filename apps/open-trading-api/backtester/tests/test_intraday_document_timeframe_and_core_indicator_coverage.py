from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
OPEN_TRADING_API_ROOT = REPO_ROOT / "apps" / "open-trading-api"

TIMEFRAME_PATHS = [
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "main.rs",
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "backtester" / "mod.rs",
    OPEN_TRADING_API_ROOT / "strategy_builder" / "frontend" / "src" / "lib" / "markets" / "strategy-timeframes.ts",
    OPEN_TRADING_API_ROOT / "backtester" / "lean_backend" / "schemas.py",
    OPEN_TRADING_API_ROOT / "backtester" / "lean_backend" / "service.py",
]
CORE_INDICATOR_PATHS = [
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "strategy.rs",
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "indicators.rs",
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "dsl.rs",
    OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "indicator_map.rs",
]

DOCUMENT_SECTION_31_TIMEFRAMES = {
    "3m",
    "5m",
    "10m",
    "15m",
    "30m",
    "120m",
    "240m",
    "1d",
    "1w",
    "1mo",
    "1y",
}
DOCUMENT_SECTION_32_INDICATORS = {
    "bollinger",
    "rsi",
    "ema",
    "sma",
    "macd",
    "stochastic",
    "atr",
    "vwap",
    "highest_high",
    "lowest_low",
    "high_pullback_level",
    "low_rebound_level",
    "recent_extrema_band",
}


def _read_all(paths: list[Path]) -> str:
    return "\n".join(path.read_text(encoding="utf-8") for path in paths)


def test_document_sections_31_and_32_remain_mapped_to_source_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    timeframe_text = _read_all(TIMEFRAME_PATHS)
    indicator_text = _read_all(CORE_INDICATOR_PATHS)
    failures: list[str] = []

    for timeframe in sorted(DOCUMENT_SECTION_31_TIMEFRAMES):
        if timeframe not in document_text:
            failures.append(f"document section 3.1 missing timeframe token: {timeframe}")
        if timeframe not in timeframe_text:
            failures.append(f"source anchors missing documented timeframe token: {timeframe}")

    for path in TIMEFRAME_PATHS:
        if path.relative_to(REPO_ROOT).as_posix() not in document_text:
            failures.append(f"document section 3.1 missing source anchor path: {path}")

    for indicator_id in sorted(DOCUMENT_SECTION_32_INDICATORS):
        if indicator_id not in document_text:
            failures.append(f"document section 3.2 missing indicator token: {indicator_id}")
        if indicator_id not in indicator_text:
            failures.append(f"source anchors missing documented indicator token: {indicator_id}")

    for path in CORE_INDICATOR_PATHS:
        if path.relative_to(REPO_ROOT).as_posix() not in document_text:
            failures.append(f"document section 3.2 missing source anchor path: {path}")

    assert not failures, "\n".join(failures)
