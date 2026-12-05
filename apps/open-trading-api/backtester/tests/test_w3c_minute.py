"""W3C raw minute preparation without a calendar prerequisite."""
from datetime import date, datetime
from zoneinfo import ZoneInfo

import httpx
import pytest
from lean_backend.historical_store import HistoricalCandleStore
from lean_service_service_builder_support import build_test_service


@pytest.mark.asyncio
async def test_w3c_raw_one_minute_preparation_needs_no_calendar(tmp_path):
    calls = []
    def reject_calendar(request):
        calls.append(str(request.url))
        return httpx.Response(409, json={'error': 'calendar unavailable'})
    store = HistoricalCandleStore(tmp_path / 'data', 'http://unused', transport=httpx.MockTransport(reject_calendar))
    path = store.root / 'us/1m/AAPL.csv'
    path.parent.mkdir(parents=True)
    stamp = int(datetime(2024, 7, 1, 9, 30, tzinfo=ZoneInfo('America/New_York')).timestamp())
    path.write_text(f'{stamp},100,102,99,101,7\n')
    service = build_test_service(tmp_path, gateway=object(), candle_store=store)
    bars = await service._load_equity_intraday('AAPL', date(2024, 7, 1), date(2024, 7, 1), '1m', 'us')
    assert [(b.open, b.high, b.low, b.close, b.volume) for b in bars] == [(100, 102, 99, 101, 7)]
    assert bars[0].time == datetime(2024, 7, 1, 9, 31)
    assert not calls


@pytest.mark.asyncio
async def test_w3c_raw_minute_keeps_chronological_rows_and_excludes_daytime(tmp_path):
    store = HistoricalCandleStore(tmp_path / 'data', 'http://unused')
    path = store.root / 'us/1m/AAPL.csv'
    path.parent.mkdir(parents=True)
    times = [(9, 29), (9, 30), (15, 59), (16, 0)]
    path.write_text(''.join(f'{int(datetime(2024, 7, 1, h, m, tzinfo=ZoneInfo("America/New_York")).timestamp())},{100+i},{102+i},{99+i},{101+i},{7+i}\n' for i, (h, m) in enumerate(times)))
    service = build_test_service(tmp_path, gateway=object(), candle_store=store)
    bars = await service._load_equity_intraday('AAPL', date(2024, 7, 1), date(2024, 7, 1), '1m', 'us')
    assert [(b.time.hour, b.time.minute, b.close, b.volume) for b in bars] == [(9, 30, 101, 7), (9, 31, 102, 8), (16, 0, 103, 9), (16, 1, 104, 10)]
