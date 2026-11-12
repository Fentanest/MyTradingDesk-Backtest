"""Read-only physical-v2 receipt binding (Rust format.rs / reader.rs)."""
import hashlib
import json
import re

_ELIG = ('listing_start_date listing_start_proof listing_end_date listing_end_proof '
         'eligibility_start_date eligibility_start_proof eligibility_end_date eligibility_end_proof').split()
_LOGICAL = 'asset market venue symbol timeframe eligibility store_ref dates'.split()
_DATE = ('trading_date state expected attempt_count next_retry_at last_error_class proof_id '
         'request_hash calendar_proof_id observed_rows observed_rows_hash proof_kind').split()


def _sha(body):
    return hashlib.sha256(body).hexdigest()


def _require(ok):
    if not ok:
        raise ValueError('recovery_conflict: physical ledger binding')


def _hex(value, length=64):
    return isinstance(value, str) and re.fullmatch('[0-9a-f]{%d}' % length, value) is not None


def _object(pairs):
    result = dict(pairs)
    _require(len(result) == len(pairs))
    return result


def _read(path, limit, digest=None):
    with path.open('rb') as stream:
        body = stream.read(limit + 1)
    _require(len(body) <= limit and (digest is None or _sha(body) == digest))
    return json.loads(body, object_pairs_hook=_object)


def _ordered(value, fields):
    _require(isinstance(value, dict) and set(value) == set(fields))
    return {key: value[key] for key in fields}


def _version(value, epoch):
    _require(value['physical_format_version'] == 2 and value['ledger_epoch'] == epoch)


def _projection(logical):
    # serde serializes typed structs in declaration order, not source JSON order.
    value = _ordered(logical, _LOGICAL)
    value['eligibility'] = _ordered(value['eligibility'], _ELIG)
    dates = []
    for item in value['dates']:
        bad = item.get('provider_bad_rows', [])
        date = _ordered({k: v for k, v in item.items() if k != 'provider_bad_rows'}, _DATE)
        _require(isinstance(bad, list) and all(isinstance(v, str) for v in bad))
        dates.append(({'provider_bad_rows': bad} | date) if bad else date)
    value['dates'] = dates
    return _sha(json.dumps(value, ensure_ascii=False, separators=(',', ':'), allow_nan=False).encode())


def check_receipt(root, coordinate, body, transaction=None):
    """Absence is allowed; every present binding must agree with received bytes."""
    namespace = root / 'candle-ingestion/series-ledger-v2'
    try:
        active = _read(namespace / 'ACTIVE.json', 131072)
    except FileNotFoundError:
        return
    try:
        epoch = active['ledger_epoch']
        _require(_hex(epoch) and _hex(active['metadata_root_sha256']))
        _version(active, epoch)
        generation = active['metadata_generation']
        _require(type(generation) is int and 0 <= generation < 2**64)
        root_ref = f"epochs/{epoch}/metadata/roots/{active['metadata_generation']}.json"
        _require(active['metadata_root_ref'] == root_ref)
        metadata = _read(namespace / root_ref, 131072, active['metadata_root_sha256'])
        _version(metadata, epoch)
        _require(metadata['metadata_generation'] == active['metadata_generation']
                 and metadata['logical_schema_version'] == 1 and len(metadata['pages']) == 256)
        for i, reference in enumerate(metadata['pages']):
            bucket, digest = reference['bucket'], reference['sha256']
            _require(bucket == f'{i:02x}' and _hex(digest)
                     and reference['path'] == f'epochs/{epoch}/metadata/pages/{bucket}/{digest}.json')
        hashed = _sha(coordinate.encode())
        reference = metadata['pages'][int(hashed[:2], 16)]
        page = _read(namespace / reference['path'], 1048576, reference['sha256'])
        _version(page, epoch)
        _require(page['bucket'] == hashed[:2])
        refs = [entry['store_ref'] for entry in page['entries']]
        _require(refs == sorted(set(refs)))
        entry = next((e for e in page['entries'] if e['store_ref'] == coordinate), None)
        if entry is None:
            return
        payload_ref = f'epochs/{epoch}/series/{hashed[:2]}/{hashed}.json'
        _require(entry['payload_ref'] == payload_ref)
        envelope = _read(namespace / payload_ref, 8388608)
        _version(envelope, epoch)
        logical = envelope['logical']
        for key in _LOGICAL[:-1]:
            _require(logical[key] == entry[key])
        receipt = envelope['projection_receipt']
        if receipt is None:
            return
        _require(isinstance(receipt['tx_id'], str) and bool(receipt['tx_id'])
                 and _hex(receipt['new_sha']) and _hex(receipt['projection_digest'])
                 and receipt['ledger_epoch'] == epoch
                 and receipt['projection_digest'] == _projection(logical)
                 and receipt['new_sha'] == _sha(body))
        if transaction is not None:
            _require(receipt['tx_id'] == transaction['tx_id']
                     and receipt['new_sha'] == transaction['new_sha'])
    except (KeyError, TypeError, OSError) as exc:
        # Missing referenced files are damage, unlike absent ACTIVE/receipt.
        raise ValueError(f'recovery_conflict: physical ledger unreadable: {coordinate}') from exc
