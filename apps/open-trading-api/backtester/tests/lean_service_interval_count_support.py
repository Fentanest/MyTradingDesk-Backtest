from __future__ import annotations

from lean_backend.service import interval_to_minutes


def interval_to_minute_count(interval: str) -> int:
    return interval_to_minutes(interval)
