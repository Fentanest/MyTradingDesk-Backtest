"""Shared HTTP API environment accessors for MCP tools."""

from __future__ import annotations

import os


def api_base_url() -> str:
    return os.environ.get(
        "TRADING_API_GATEWAY_URL",
        os.environ.get(
            "KIS_API_BASE_URL",
            f"http://127.0.0.1:{os.environ.get('API_GATEWAY_PORT', '3097')}",
        ),
    ).rstrip("/")


def trade_mode() -> str:
    return "prod"


def api_timeout(default: float = 30.0) -> float:
    raw = os.environ.get("KIS_API_TIMEOUT", str(default))
    try:
        return float(raw)
    except ValueError:
        return default
