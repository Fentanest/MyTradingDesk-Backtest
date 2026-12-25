"""Internal market wall-clock helpers aligned with WTS mtd_shared.market_clock."""

from __future__ import annotations

from datetime import UTC, datetime
from zoneinfo import ZoneInfo

KST = ZoneInfo("Asia/Seoul")
ET = ZoneInfo("America/New_York")

MARKET_ZONES = {
    "kr": KST,
    "us": ET,
}

DEFAULT_ZONE_KEY = "kr"


def market_zone(market: str | None) -> ZoneInfo:
    """Return the wall-clock zone for ``market`` (defaults to KR)."""
    key = (market or "").strip().lower()
    return MARKET_ZONES.get(key, MARKET_ZONES[DEFAULT_ZONE_KEY])


def utc_now() -> datetime:
    """Current UTC-aware instant."""
    return datetime.now(UTC)


def iso_utc(
    value: datetime,
    *,
    require_aware: bool = False,
    drop_microseconds: bool = True,
) -> str:
    """Format ``value`` as UTC ISO-8601 with a ``Z`` suffix."""
    if require_aware and value.utcoffset() is None:
        raise ValueError("timestamps require an explicit timezone")
    current = (
        value.replace(tzinfo=UTC)
        if value.utcoffset() is None
        else value.astimezone(UTC)
    )
    if drop_microseconds:
        current = current.replace(microsecond=0)
    return current.isoformat().replace("+00:00", "Z")
