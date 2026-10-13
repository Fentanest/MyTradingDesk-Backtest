from __future__ import annotations

from lean_backend.service import detect_market


def detect_market_for_symbols(symbols: list[str]) -> str:
    return detect_market(symbols)
