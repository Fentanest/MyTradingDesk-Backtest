from __future__ import annotations

from pathlib import Path

import pytest
from lean_backend.service import LeanBacktestError
from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_us_request_support import build_us_daily_request


@pytest.mark.asyncio
async def test_service_perform_backtest_refuses_us_symbols(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    # AU-B-COST: LEAN 미장 경로는 국장 비용(거래세·KRX 호가)으로 계산했다.
    # 미장 비용(SEC·거래세 없음)은 Rust 만 갖고 있으므로 LEAN 은 미장을 거부한다.
    service = build_backtest_service(tmp_path)
    request = build_us_daily_request()
    patch_successful_backtest(service, monkeypatch)

    with pytest.raises(LeanBacktestError, match="LEAN_MARKET_CONTEXT_UNSUPPORTED"):
        await service._perform_backtest("job-us", request)
