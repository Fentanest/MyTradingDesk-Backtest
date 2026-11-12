"""Read received CSV values while rejecting actual WAL/CSV damage.

NCW2 is the Rust candle_wal frame format. Missing WAL/proof and diagnostic
markers do not authorize or forbid data; present transactions must be settled.
"""
import hashlib
import json


def read_canonical_text(path):
    body = path.read_bytes()
    store = next((p for p in path.parents if p.name == 'candle-store'), None)
    if store is not None:
        coordinate = path.relative_to(store.parent).as_posix()
        wal = store.parent / 'candle-ingestion/wal' / (hashlib.sha256(coordinate.encode()).hexdigest() + '.wal')
        try:
            stream = wal.open('rb')
        except FileNotFoundError:
            stream = None
        if stream is not None:
            with stream:
                prepare, committed, applied, aborted, last = None, False, False, False, None
                while header := stream.read(40):
                    if len(header) != 40 or header[:4] != b'NCW2':
                        raise ValueError(f'recovery_conflict: WAL framing: {coordinate}')
                    size = int.from_bytes(header[4:8], 'big')
                    if size > 64 * 1024 * 1024:
                        raise ValueError(f'recovery_conflict: WAL frame size: {coordinate}')
                    payload = stream.read(size)
                    if len(payload) != size or hashlib.sha256(header[4:8] + payload).digest() != header[8:]:
                        raise ValueError(f'recovery_conflict: WAL checksum: {coordinate}')
                    record = json.loads(payload)
                    if not isinstance(record, dict) or not isinstance(record.get('tx_id'), str):
                        raise ValueError(f'recovery_conflict: WAL record: {coordinate}')
                    last = record.get('kind')
                    if last == 'PREPARE':
                        if (not all(isinstance(record.get(k), str) for k in ('coordinate', 'new_sha', 'temp_name'))
                                or not isinstance(record.get('proof_ids'), list)
                                or not all(isinstance(v, str) for v in record['proof_ids'])
                                or record.get('old_sha') is not None and not isinstance(record['old_sha'], str)
                                or not isinstance(record.get('replace_image', False), bool)):
                            raise ValueError(f'recovery_conflict: malformed PREPARE: {coordinate}')
                        if prepare is not None and not committed and not aborted:
                            raise ValueError(f'recovery_conflict: overlapping PREPARE: {coordinate}')
                        prepare, committed, applied, aborted = record, False, False, False
                    elif prepare is None or record.get('tx_id') != prepare.get('tx_id'):
                        raise ValueError(f'recovery_conflict: WAL transaction: {coordinate}')
                    elif last == 'COMMIT':
                        committed = True
                    elif last == 'APPLIED' and committed:
                        applied = True
                    elif last == 'ABORT' and not committed:
                        aborted = prepare.get('replace_image', False)
                        if not aborted:
                            prepare = None
                    else:
                        raise ValueError(f'recovery_conflict: WAL terminal: {coordinate}')
                if prepare is not None:
                    if prepare.get('coordinate') != coordinate:
                        raise ValueError(f'recovery_conflict: WAL coordinate: {coordinate}')
                    if not aborted and not (committed and applied and last == 'APPLIED'):
                        raise ValueError(f'recovery_pending: unapplied WAL: {coordinate}')
                    expected = prepare.get('old_sha') if aborted else prepare.get('new_sha')
                    if hashlib.sha256(body).hexdigest() != expected:
                        raise ValueError(f'recovery_conflict: WAL/CSV checksum: {coordinate}')
    text = body.decode('utf-8')
    for line in text.splitlines():
        cols = line.split(',')
        if len(cols) == 10:
            content = hashlib.sha256(','.join(cols[:8]).encode()).hexdigest()
            if hashlib.sha256((content + cols[8]).encode()).hexdigest() != cols[9]:
                raise ValueError(f'recovery_conflict: candle row_hash: {path.name}')
    return text
