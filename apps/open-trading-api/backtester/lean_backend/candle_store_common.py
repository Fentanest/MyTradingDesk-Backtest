"""Internal candle-store normalization aligned with WTS mtd_shared.candle_store."""

from __future__ import annotations

from datetime import date, datetime

DAILY_TIMEFRAMES = frozenset({"D", "W", "M", "Y"})


class CandleStoreError(RuntimeError):
    """Base error for checked historical reads."""


class CandleStoreDataError(CandleStoreError):
    """Raised when a canonical file violates the integrity contract."""


def safe_component(raw: str) -> str:
    """Return a validated path component or raise CandleStoreDataError."""
    value = raw.strip()
    if (
        not value
        or ".." in value
        or any(
            not (char.isascii() and (char.isalnum() or char in "-_@."))
            for char in value
        )
    ):
        raise CandleStoreDataError(
            f"unsafe candle-store component: {raw!r}"
        )
    return value


def normalize_timeframe(raw: str) -> str:
    """Normalize common interval aliases to the physical store timeframe."""
    value = raw.strip()
    lowered = value.lower()
    return {
        "d": "D",
        "1d": "D",
        "w": "W",
        "1w": "W",
        "m": "M",
        "1mo": "M",
        "y": "Y",
        "1y": "Y",
    }.get(lowered, lowered)


def coerce_date(value: str | date) -> date:
    """Coerce an ISO date string, date, or datetime to a date."""
    if isinstance(value, datetime):
        return value.date()
    if isinstance(value, date):
        return value
    return date.fromisoformat(value)
