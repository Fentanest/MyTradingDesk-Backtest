"""P4b contract tests for the LEAN candle-store provider."""

from __future__ import annotations

import json
from datetime import UTC, date, datetime
from pathlib import Path

import httpx
import pytest

from lean_backend.historical_store import (
    CandleStoreRangeError,
    HistoricalCandleStore,
    map_index_symbol,
)


def _write(root: Path, relative: str, rows: list[str]) -> None:
    path = root / "candle-store" / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")


@pytest.mark.asyncio
async def test_headerless_ohlcv_maps_epoch_to_daily_and_kst_wall_clock(tmp_path: Path) -> None:
    daily_ts = int(datetime(2024, 5, 2, tzinfo=UTC).timestamp())
    minute_ts = int(datetime(2024, 5, 2, 0, 0, tzinfo=UTC).timestamp())
    _write(tmp_path, "krx/D/005930.csv", [f"{daily_ts},1,3,0.5,2,9"])
    _write(tmp_path, "krx/1m/005930.csv", [f"{minute_ts},10,13,9,12,99"])
    store = HistoricalCandleStore(tmp_path, "http://core.test")

    daily = await store.fetch_equity(
        market="krx",
        symbol="A005930",
        timeframe="1d",
        start_date=date(2024, 5, 2),
        end_date=date(2024, 5, 2),
    )
    minute = await store.fetch_equity(
        market="krx",
        symbol="005930",
        timeframe="1m",
        start_date=date(2024, 5, 2),
        end_date=date(2024, 5, 2),
    )

    assert daily[0].time.tzinfo is None
    assert daily[0].time.timetuple()[:6] == (2024, 5, 2, 0, 0, 0)
    assert (daily[0].open, daily[0].high, daily[0].low, daily[0].close, daily[0].volume) == (
        1.0,
        3.0,
        0.5,
        2.0,
        9.0,
    )
    assert minute[0].time.tzinfo is None
    assert minute[0].time.timetuple()[:6] == (2024, 5, 2, 9, 0, 0)


@pytest.mark.asyncio
async def test_us_intraday_uses_eastern_wall_clock_and_index_symbols_map(tmp_path: Path) -> None:
    ts = int(datetime(2024, 7, 1, 13, 30, tzinfo=UTC).timestamp())
    _write(tmp_path, "us/1m/BRK.B.csv", [f"{ts},1,1,1,1,1"])
    store = HistoricalCandleStore(tmp_path, "http://core.test")

    bars = await store.fetch_equity(
        market="us",
        symbol="brk.b",
        timeframe="1m",
        start_date=date(2024, 7, 1),
        end_date=date(2024, 7, 1),
    )

    assert bars[0].time.tzinfo is None
    assert bars[0].time.timetuple()[:6] == (2024, 7, 1, 9, 30, 0)
    assert map_index_symbol("krx", "0001") == "001"
    assert map_index_symbol("us", "spx") == "SPI@SPX"


@pytest.mark.asyncio
async def test_range_miss_posts_typed_request_and_raises_with_idempotency(tmp_path: Path) -> None:
    captured: dict[str, object] = {}

    def handler(request: httpx.Request) -> httpx.Response:
        captured.update(json.loads(request.content))
        return httpx.Response(
            202,
            json={
                "status": "requested",
                "request": {"idempotency_key": "equity_us:us:MISSING:D"},
            },
        )

    store = HistoricalCandleStore(
        tmp_path,
        "http://core.test",
        transport=httpx.MockTransport(handler),
    )
    with pytest.raises(CandleStoreRangeError) as raised:
        await store.fetch_equity(
            market="us",
            symbol="MISSING",
            timeframe="D",
            start_date=date(2020, 1, 1),
            end_date=date(2024, 1, 1),
        )

    assert raised.value.request_id == "equity_us:us:MISSING:D"
    assert captured["key"] == {
        "asset": "equity_us",
        "market": "us",
        "symbol": "MISSING",
        "timeframe": "D",
    }
    assert captured["required_start_ts"] == 1577836800
    assert captured["required_end_ts"] == 1704067200


@pytest.mark.asyncio
async def test_range_miss_outside_collection_targets_carries_the_refusal(tmp_path: Path) -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(409, json={"status": "not_collected", "reason": "수집 대상 아님"})

    store = HistoricalCandleStore(tmp_path, "http://core.test", transport=httpx.MockTransport(handler))
    with pytest.raises(CandleStoreRangeError) as raised:
        await store.fetch_equity(
            market="us",
            symbol="TSLA",
            timeframe="D",
            start_date=date(2020, 1, 1),
            end_date=date(2024, 1, 1),
        )

    assert raised.value.request_id is None
    assert raised.value.not_collected == "수집 대상 아님"
    assert "not_collected=수집 대상 아님" in str(raised.value)


def _v2(line: str) -> str:
    import hashlib
    content = line + ",ls,adjusted"
    proof_id = "1" * 64
    content_hash = hashlib.sha256(content.encode()).hexdigest()
    row_hash = hashlib.sha256((content_hash + proof_id).encode()).hexdigest()
    return f"{content},{proof_id},{row_hash}"


@pytest.mark.asyncio
async def test_v2_us_minute_keeps_the_true_epoch_and_et_label(tmp_path):
    ts = int(datetime(2024, 7, 1, 13, 30, tzinfo=UTC).timestamp())
    _write(tmp_path, "us/1m/AAPL.csv", [_v2(f"{ts},100,101,99,100,10")])
    bars = await HistoricalCandleStore(tmp_path, "http://core.test").fetch_equity(
        market="us", symbol="AAPL", timeframe="1m", start_date=date(2024, 7, 1), end_date=date(2024, 7, 1)
    )
    assert bars[0].time.timetuple()[:6] == (2024, 7, 1, 9, 30, 0)
