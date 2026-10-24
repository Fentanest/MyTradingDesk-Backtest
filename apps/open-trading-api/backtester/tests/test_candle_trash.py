import json
from datetime import date

import pytest
from lean_backend.historical_store import (
    CandleStoreDataError,
    CandleStoreRangeError,
    HistoricalCandleStore,
    is_trashed,
)


@pytest.mark.asyncio
async def test_trash_predicate_and_reader_restore_without_miss(tmp_path):
    record = tmp_path / 'shared/candle-trash/us-AAPL.json'
    record.parent.mkdir(parents=True)
    store = HistoricalCandleStore(tmp_path, 'http://unreachable.invalid')
    assert not is_trashed(tmp_path, 'us', 'AAPL')
    for state in ('trashed', 'deleting', 'deleted'):
        record.write_text(json.dumps(dict(market='us', symbol='AAPL', state=state)))
        assert is_trashed(tmp_path, 'us', 'AAPL')
    with pytest.raises(CandleStoreRangeError, match='휴지통'):
        await store.fetch_equity(market='us', symbol='AAPL', timeframe='D', start_date=date(2026, 9, 1), end_date=date(2026, 9, 2))
    record.write_text(json.dumps(dict(market='us', symbol='AAPL', state='restored')))
    assert not is_trashed(tmp_path, 'us', 'AAPL')
    record.write_text('{')
    with pytest.raises(CandleStoreDataError, match='휴지통 확인 불가'):
        is_trashed(tmp_path, 'us', 'AAPL')
