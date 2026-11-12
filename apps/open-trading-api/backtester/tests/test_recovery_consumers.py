"""실제 WAL 손상/복구 미완과 marker-only를 LEAN 소비자 값으로 구별한다."""
import hashlib
import json
from datetime import date
from pathlib import Path

import httpx
import pytest

from lean_backend.historical_store import CandleStoreDataError, HistoricalCandleStore
from lean_backend.index_year import read_years


def _fixture(root: Path):
    path = root / 'candle-store/us/D/AAPL.csv'
    path.parent.mkdir(parents=True)
    body = b'1735689600,100,102,99,101,7\n'
    path.write_bytes(body)
    coordinate = path.relative_to(root).as_posix()
    wal = root / 'candle-ingestion/wal' / (hashlib.sha256(coordinate.encode()).hexdigest() + '.wal')
    wal.parent.mkdir(parents=True)
    frames = []
    for record in [dict(kind='PREPARE', tx_id='test', coordinate=coordinate,
                        old_sha=None, new_sha=hashlib.sha256(body).hexdigest(),
                        proof_ids=[], temp_name='AAPL.csv.test.tmp'),
                   dict(kind='COMMIT', tx_id='test'), dict(kind='APPLIED', tx_id='test')]:
        payload = json.dumps(record).encode()
        length = len(payload).to_bytes(4, 'big')
        frames.append(b'NCW2' + length + hashlib.sha256(length + payload).digest() + payload)
    wal.write_bytes(b''.join(frames))
    return path, wal, frames


def _store(root):
    def reject(request):
        raise AssertionError(f'수집/네트워크 요청 금지: {request.url.path}')
    return HistoricalCandleStore(root, 'http://unused', transport=httpx.MockTransport(reject))


@pytest.mark.asyncio
@pytest.mark.parametrize('damage', ['middle', 'unapplied', 'csv'])
async def test_lean_consumers_reject_actual_recovery_damage(tmp_path, damage):
    path, wal, frames = _fixture(tmp_path)
    if damage == 'middle':
        broken = bytearray(wal.read_bytes())
        broken[12] ^= 1
        wal.write_bytes(broken)
    elif damage == 'unapplied':
        wal.write_bytes(b''.join(frames[:-1]))
    else:
        path.write_bytes(b'1735689600,100,105,99,104,7\n')
    with pytest.raises(CandleStoreDataError, match='recovery_'):
        await _store(tmp_path).fetch_equity(market='us', symbol='AAPL', timeframe='D',
                                           start_date=date(2025, 1, 1), end_date=date(2025, 1, 1))
    with pytest.raises(ValueError, match='recovery_'):
        read_years(path)


@pytest.mark.asyncio
async def test_lean_marker_and_absent_wal_preserve_received_values(tmp_path):
    path, wal, _ = _fixture(tmp_path)
    path.with_suffix('.csv.recovery-conflict').write_text('diagnostic-only')
    for present in (True, False):
        if not present:
            wal.unlink()
        bars = await _store(tmp_path).fetch_equity(market='us', symbol='AAPL', timeframe='D',
                                                 start_date=date(2025, 1, 1), end_date=date(2025, 1, 1))
        assert [(b.open, b.high, b.low, b.close, b.volume) for b in bars] == [(100, 102, 99, 101, 7)]
        assert read_years(path)[0]['ohlcv'] == [100, 102, 99, 101, 7]
