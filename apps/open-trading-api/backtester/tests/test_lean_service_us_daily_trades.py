from __future__ import annotations

import pytest
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_us_request_support import build_us_daily_request


def test_market_context_refuses_us_symbols_even_when_market_field_is_kr() -> None:
    # AU-B-COST: market 기본값(kr)에 미장 종목을 실어도 LEAN 미장 경로로 새지 않는다.
    request = build_us_daily_request()
    request.market = "kr"
    assert request.market == "kr"
    with pytest.raises(LeanBacktestError, match="LEAN_MARKET_CONTEXT_UNSUPPORTED"):
        validate_lean_market_context(request)
