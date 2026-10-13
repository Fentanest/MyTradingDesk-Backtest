from __future__ import annotations

import pytest

from lean_service_market_interval_test_support import (
    detect_market_for_symbols,
    interval_to_minute_count,
)


def test_detect_market_and_interval_helpers() -> None:
    assert detect_market_for_symbols(["005930", "000660"]) == "krx"
    assert detect_market_for_symbols(["AAPL", "BRK.B"]) == "us"
    assert interval_to_minute_count("15m") == 15
    assert interval_to_minute_count("60m") == 60

    with pytest.raises(Exception, match="혼합 시장"):
        detect_market_for_symbols(["005930", "AAPL"])

    with pytest.raises(Exception, match="지원하지 않는 분봉"):
        interval_to_minute_count("2h")
