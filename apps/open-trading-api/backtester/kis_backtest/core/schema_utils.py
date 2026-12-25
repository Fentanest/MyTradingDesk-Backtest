"""Shared validation helpers for strategy schemas."""

from __future__ import annotations

import re


def validate_strategy_id(value: str) -> str:
    """Restrict strategy IDs to code- and path-safe identifiers."""
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", value):
        raise ValueError(
            "strategy.id must be 1-64 characters using letters, numbers, '_' or '-'"
        )
    return value
