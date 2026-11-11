"""Reported W3C regressions: existing index aliases/markers and raw 1m input."""
from datetime import UTC, date, datetime

import pytest

from lean_backend.historical_store import HistoricalCandleStore


@pytest.mark.asyncio
@pytest.mark.parametrize(('target', 'marker'), [('SPI@SPX', False), ('spx', True)])
async def test_w3c_received_open_year_uses_existing_alias_and_ignores_audit_marker(tmp_path, target, marker):
    store = HistoricalCandleStore(tmp_path / 'data', 'http://unused')
    path = store.root / 'index/us/M/SPI@SPX.csv'
    path.parent.mkdir(parents=True)
    stamp = int(datetime(2026, 1, 1, tzinfo=UTC).timestamp())
    original = f'{stamp},100,125,99,120,7\n'
    path.write_text(original)
    if marker:
        path.with_suffix('.csv.recovery-conflict').write_text(
            '{"schema":"candle-audit-quarantine","error_class":"audit_evidence_conflict","source_kind":"canonical_proof_raw"}')
    months = await store.fetch_index(market='us', symbol=target, timeframe='1mo',
                                    start_date=date(2026, 1, 1), end_date=date(2026, 1, 1))
    years = await store.fetch_index(market='us', symbol=target, timeframe='1y',
                                   start_date=date(2026, 1, 1), end_date=date(2026, 12, 31))
    assert [(b.close, b.volume) for b in months] == [(120, 7)]
    assert [(b.open, b.high, b.low, b.close, b.volume) for b in years] == [(100, 125, 99, 120, 7)]
    assert path.read_text() == original
    assert not (store.root / 'index/us/Y').exists()
