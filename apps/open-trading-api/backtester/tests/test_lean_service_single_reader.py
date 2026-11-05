"""P4c candle-store single-reader regression tests.

The removed context-service cache and broker-chart fallback must not reappear:
a missing canonical range is an explicit user-facing data error.
"""

from __future__ import annotations

from datetime import date

import pytest

from lean_backend.historical_store import CandleStoreRangeError
from lean_backend.service import LeanBacktestError
from lean_service_service_builder_support import build_test_service


class FailingGateway:
    async def fetch_domestic_intraday_day(self, *_args, **_kwargs):  # pragma: no cover
        raise AssertionError("broker chart fallback must not run")


class MissingHistoricalStore:
    def has_equity_period(self, *_args):
        return False

    async def fetch_equity(self, **kwargs):
        raise CandleStoreRangeError(
            asset="equity_kr",
            market="krx",
            symbol=kwargs["symbol"],
            timeframe=kwargs["timeframe"],
            start_date=kwargs["start_date"],
            end_date=kwargs["end_date"],
            request_id="equity_kr:krx:005930:1m",
        )


@pytest.mark.asyncio
async def test_krx_intraday_missing_store_range_is_not_backfilled(tmp_path, caplog):
    trading_date = date(2024, 5, 2)
    service = build_test_service(
        tmp_path,
        gateway=FailingGateway(),
        candle_store=MissingHistoricalStore(),
    )

    with pytest.raises(LeanBacktestError, match="국내 주식 분봉을 불러오지 못했습니다") as error:
        await service._load_or_fetch_krx_intraday(
            "005930",
            trading_date,
            trading_date,
            "1m",
            "vps",
        )
    assert "equity_kr:krx:005930:1m" in str(error.value.__cause__)

    assert "현재 처리 상태를 확인하지 못했습니다" in str(error.value)
    assert "equity_kr:krx:005930:1m" in caplog.text


@pytest.mark.asyncio
async def test_krx_daily_not_collected_guides_registration(tmp_path, caplog):
    class NotCollectedStore:
        async def fetch_equity(self, **kwargs):
            raise CandleStoreRangeError(
                asset="equity_kr", market="krx", symbol=kwargs["symbol"],
                timeframe="D", start_date=kwargs["start_date"], end_date=kwargs["end_date"],
                not_collected="수집 대상 아님",
            )
    service = build_test_service(tmp_path, gateway=FailingGateway(), candle_store=NotCollectedStore())
    with pytest.raises(LeanBacktestError, match="수집 대상으로 등록") as error:
        await service._load_or_fetch_krx_daily("005930", date(2024, 5, 2), date(2024, 5, 2), "vps")
    assert "보충 수집을 요청했습니다" not in str(error.value)
    assert "not_collected=수집 대상 아님" in caplog.text
