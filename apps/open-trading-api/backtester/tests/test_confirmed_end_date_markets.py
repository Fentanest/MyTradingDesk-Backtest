"""KRUS4: selected axes and retained evidence, never wall-clock promotion."""
import hashlib
import json
from datetime import UTC, datetime
from types import SimpleNamespace

import pytest
from fastapi.testclient import TestClient

from lean_backend.app import create_app
from lean_backend.historical_store import HistoricalCandleStore


def write_row(root, venue, period, symbol, day, *, response_at='2024-09-03T00:00:00Z', coordinate=None):
    path = root / f'candle-store/{venue}/{period}/{symbol}.csv'
    path.parent.mkdir(parents=True, exist_ok=True)
    raw = b'{"retained":"fixture"}'
    raw_hash = hashlib.sha256(raw).hexdigest()
    raw_ref = f'candle-ingestion/provider-raw/{raw_hash}.json'
    (root / raw_ref).parent.mkdir(parents=True, exist_ok=True)
    (root / raw_ref).write_bytes(raw)
    ts = int(datetime.fromisoformat(day).replace(tzinfo=UTC).timestamp())
    text = f'{ts},100,101,99,100,10,ls,adjusted'
    content = hashlib.sha256(text.encode()).hexdigest()
    proof = dict(coordinate=coordinate or path.relative_to(root).as_posix(), source='ls', price_basis='adjusted',
                 row_content_hashes=[content], provider_proofs=[dict(provider='ls',
                 endpoint_tr='g3204' if venue == 'us' else 't8451', http_status=200,
                 response_at=response_at, response_hash=raw_hash, raw_response_ref=raw_ref,
                 end_proof={'kind': 'terminal'})])
    payload = json.dumps(proof).encode()
    proof_id = hashlib.sha256(payload).hexdigest()
    proof_path = root / f'candle-ingestion/row-proofs/{proof_id}.json'
    proof_path.parent.mkdir(parents=True, exist_ok=True)
    proof_path.write_bytes(payload)
    path.write_text(f'{text},{proof_id},{hashlib.sha256((content + proof_id).encode()).hexdigest()}\n')
    return path, root / raw_ref


@pytest.mark.parametrize('venue,symbol', [('us', 'AAPL'), ('nxt', '005930'), ('unified', '005930')])
@pytest.mark.parametrize('interval,period,label', [('1d', 'D', '2024-08-30'), ('1w', 'W', '2024-08-26')])
def test_selected_market_and_venue_end_date(tmp_path, venue, symbol, interval, period, label):
    write_row(tmp_path, venue, period, symbol, label)
    if period != 'D':
        write_row(tmp_path, venue, 'D', symbol, '2024-08-30')
    market = 'us' if venue == 'us' else 'kr'
    with TestClient(create_app(SimpleNamespace(data_root=tmp_path))) as client:
        response = client.get('/api/backtest/confirmed-end-date', params=dict(symbols=symbol, interval=interval, market=market, venue=venue))
    assert response.status_code == 200
    assert response.json()['data']['end_date'] == '2024-08-30'
    # A neighboring venue file cannot supply this selected axis.
    if venue != 'us':
        assert HistoricalCandleStore(tmp_path, '').latest_confirmed_end_date([symbol], interval, 'kr', 'krx') is None


@pytest.mark.parametrize('damage,expected', [('legacy', '2024-08-30'), ('coordinate', '2024-08-30'),
                                              ('raw', '2024-08-30'), ('early', '2024-08-30'), ('recovery', '2024-08-30')])
def test_end_date_is_the_last_received_row_without_evidence_or_closure(tmp_path, damage, expected):
    path, raw = write_row(tmp_path, 'us', 'D', 'AAPL', '2024-08-30',
                          response_at='2024-08-30T18:00:00Z' if damage == 'early' else '2024-09-02T00:00:00Z',
                          coordinate='candle-store/us/D/MSFT.csv' if damage == 'coordinate' else None)
    if damage == 'legacy':
        path.write_text(','.join(path.read_text().split(',')[:6]))
    if damage == 'raw':
        raw.write_bytes(b'changed')
    if damage == 'recovery':
        path.with_suffix('.csv.recovery-conflict').touch()
    # Proof binding and provider closure are not consulted; only an unreadable axis returns no date.
    assert HistoricalCandleStore(tmp_path, '').latest_confirmed_end_date(['AAPL'], '1d', 'us', 'us') == expected


def test_all_symbols_and_invalid_axis_are_not_silently_accepted(tmp_path):
    write_row(tmp_path, 'us', 'D', 'AAPL', '2024-08-30')
    write_row(tmp_path, 'us', 'D', 'MSFT', '2024-08-29')
    store = HistoricalCandleStore(tmp_path, '')
    assert store.latest_confirmed_end_date(['AAPL', 'MSFT'], '1d', 'us', 'us') == '2024-08-29'
    assert store.latest_confirmed_end_date(['AAPL', 'NVDA'], '1d', 'us', 'us') is None
    with pytest.raises(ValueError):
        store.latest_confirmed_end_date(['../AAPL'], '1d', 'us', 'us')
    with pytest.raises(ValueError):
        store.latest_confirmed_end_date(['005930'], '1d', 'kr', 'us')
