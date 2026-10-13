from __future__ import annotations

from lean_service_resample_bars_test_support import (
    resample_six_one_minute_bars_to_five_minutes,
)


def test_resample_bars_to_five_minutes() -> None:
    bars = resample_six_one_minute_bars_to_five_minutes()
    assert len(bars) == 2
    assert bars[0].time.strftime("%H:%M") == "09:00"
    assert bars[1].time.strftime("%H:%M") == "09:05"
    assert bars[1].volume == 50
