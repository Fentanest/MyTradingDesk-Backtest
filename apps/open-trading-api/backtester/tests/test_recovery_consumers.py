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
    reason = 'recovery_pending' if damage == 'unapplied' else 'recovery_conflict'
    with pytest.raises(CandleStoreDataError, match=reason):
        await _store(tmp_path).fetch_equity(market='us', symbol='AAPL', timeframe='D',
                                           start_date=date(2025, 1, 1), end_date=date(2025, 1, 1))
    with pytest.raises(ValueError, match=reason):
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


def _physical_receipt(root, path):
    """Independent physical-v2 fixture; file bytes and typed projection differ."""
    coordinate = path.relative_to(root).as_posix()
    epoch = 'e' * 64
    namespace = root / 'candle-ingestion/series-ledger-v2'
    def put(ref, value):
        dest = namespace / ref
        dest.parent.mkdir(parents=True, exist_ok=True)
        body = json.dumps(value, separators=(',', ':')).encode()
        dest.write_bytes(body)
        return hashlib.sha256(body).hexdigest()
    eligibility = dict(listing_start_date=None, listing_start_proof='', listing_end_date=None,
                       listing_end_proof='', eligibility_start_date='2025-01-01',
                       eligibility_start_proof='', eligibility_end_date=None, eligibility_end_proof='')
    day = dict(trading_date='2025-01-01', state='complete', expected=True, attempt_count=1,
               next_retry_at=None, last_error_class=None, proof_id='', request_hash='',
               calendar_proof_id='', observed_rows=1, observed_rows_hash='', proof_kind='')
    logical = dict(asset='equity_us', market='us', venue='regular', symbol='AAPL', timeframe='D',
                   eligibility=eligibility, store_ref=coordinate, dates=[day])
    projection = hashlib.sha256(json.dumps(logical, separators=(',', ':')).encode()).hexdigest()
    receipt = dict(tx_id='test', new_sha=hashlib.sha256(path.read_bytes()).hexdigest(),
                   projection_digest=projection, ledger_epoch=epoch)
    hashed = hashlib.sha256(coordinate.encode()).hexdigest()
    payload_ref = f'epochs/{epoch}/series/{hashed[:2]}/{hashed}.json'
    # Reverse source key order: the digest must use typed Rust declaration order.
    envelope = dict(physical_format_version=2, ledger_epoch=epoch,
                    logical=dict(reversed(list(logical.items()))), projection_receipt=receipt)
    put(payload_ref, envelope)
    pages = []
    for i in range(256):
        bucket = f'{i:02x}'
        entries = [dict(**{k: v for k, v in logical.items() if k != 'dates'}, payload_ref=payload_ref)] if bucket == hashed[:2] else []
        page = dict(physical_format_version=2, ledger_epoch=epoch, bucket=bucket, entries=entries)
        raw = json.dumps(page, separators=(',', ':')).encode()
        digest = hashlib.sha256(raw).hexdigest()
        ref = f'epochs/{epoch}/metadata/pages/{bucket}/{digest}.json'
        put(ref, page)
        pages.append(dict(bucket=bucket, path=ref, sha256=digest))
    metadata = dict(physical_format_version=2, ledger_epoch=epoch, metadata_generation=1,
                    logical_schema_version=1, reconciled_at='', window_start='2025-01-01',
                    window_end='2025-01-01', scan_complete=True, stats={}, pages=pages)
    ref = f'epochs/{epoch}/metadata/roots/1.json'
    digest = put(ref, metadata)
    put('ACTIVE.json', dict(physical_format_version=2, ledger_epoch=epoch, metadata_generation=1,
                           metadata_root_ref=ref, metadata_root_sha256=digest, migration_id='test'))
    return namespace / payload_ref, envelope


@pytest.mark.asyncio
@pytest.mark.parametrize('damage', ['csv', 'logical', 'receipt_epoch', 'tx', 'active_root', 'generation'])
async def test_lean_active_receipt_checks_received_image_without_wal(tmp_path, damage):
    path, wal, _ = _fixture(tmp_path)
    payload, envelope = _physical_receipt(tmp_path, path)
    # Real consumers first accept the bound receipt, including reordered JSON.
    assert read_years(path)[0]['ohlcv'] == [100, 102, 99, 101, 7]
    if damage != 'tx':
        wal.unlink()
    if damage == 'csv':
        path.write_bytes(b'1735689600,100,105,99,104,7\n')
    elif damage == 'logical':
        envelope['logical']['dates'][0]['observed_rows'] = 2
    elif damage == 'receipt_epoch':
        envelope['projection_receipt']['ledger_epoch'] = 'f' * 64
    elif damage == 'tx':
        envelope['projection_receipt']['tx_id'] = 'foreign'
    else:
        active = tmp_path / 'candle-ingestion/series-ledger-v2/ACTIVE.json'
        value = json.loads(active.read_bytes())
        if damage == 'generation':
            value['metadata_generation'] = True  # Rust's u64 rejects a JSON bool.
        else:
            value['metadata_root_ref'] = '../escape'
        active.write_text(json.dumps(value))
    payload.write_text(json.dumps(envelope))
    with pytest.raises(ValueError, match='recovery_conflict: physical ledger'):
        read_years(path)
    with pytest.raises(CandleStoreDataError, match='recovery_conflict: physical ledger'):
        await _store(tmp_path).fetch_equity(market='us', symbol='AAPL', timeframe='D',
                                           start_date=date(2025, 1, 1), end_date=date(2025, 1, 1))


def test_lean_absent_receipt_and_coordinate_do_not_block(tmp_path):
    path, wal, _ = _fixture(tmp_path)
    payload, envelope = _physical_receipt(tmp_path, path)
    wal.unlink()
    envelope['projection_receipt'] = None
    payload.write_text(json.dumps(envelope))
    assert read_years(path)[0]['ohlcv'] == [100, 102, 99, 101, 7]
    other = path.with_name('MSFT.csv')
    other.write_bytes(path.read_bytes())
    assert read_years(other)[0]['ohlcv'] == [100, 102, 99, 101, 7]


@pytest.mark.parametrize('tail', [b'NCW2\0\0', b'NCW2\0\0\0\x10' + b'x' * 32 + b'{'])
def test_lean_torn_tail_is_pending_until_owner_repairs(tmp_path, tail):
    path, wal, frames = _fixture(tmp_path)
    original = b''.join(frames)
    wal.write_bytes(original + tail)
    before = wal.read_bytes()
    with pytest.raises(ValueError, match='recovery_pending: repairable WAL tail'):
        read_years(path)
    assert wal.read_bytes() == before  # Read-only consumer cannot truncate.
    wal.write_bytes(original)  # Synthetic owner repair, never operating data.
    assert read_years(path)[0]['ohlcv'] == [100, 102, 99, 101, 7]
