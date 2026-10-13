"""U35 consumption only; Rust copy: src/index_year.rs. Never persists Y rows."""
import hashlib
import json
import math
from datetime import UTC, datetime, timedelta
from zoneinfo import ZoneInfo

ET = ZoneInfo('America/New_York')


def visible_at(ts, timeframe):
    day = datetime.fromtimestamp(ts, UTC)
    if timeframe == '1y':
        end = datetime(day.year + 1, 1, 1)
    elif timeframe == '1mo':
        end = datetime(day.year + (day.month == 12), day.month % 12 + 1, 1)
    elif timeframe == '1w':
        end = day.replace(tzinfo=None, hour=0, minute=0, second=0) + timedelta(days=7-day.weekday())
    else:
        return ts
    return int(end.replace(tzinfo=ET).timestamp())


def closed_years(rows, as_of):
    years = {}
    for row in rows:
        day = datetime.fromtimestamp(row['ts'], UTC)
        months = years.setdefault(day.year, {})
        if day.month in months:
            raise ValueError(f'YEAR_MONTHS_DUPLICATE: {day.year}-{day.month}')
        months[day.month] = row
    if not years:
        raise ValueError('YEAR_MONTHS_INCOMPLETE: empty monthly input')
    keys = sorted(years)
    if any(b != a + 1 for a, b in zip(keys, keys[1:])):
        raise ValueError('YEAR_MONTHS_INCOMPLETE: missing year in monthly coverage')
    result = []
    for year, months in sorted(years.items()):
        if as_of < datetime(year + 1, 1, 1, tzinfo=ET).timestamp():
            raise ValueError(f'YEAR_NOT_CLOSED: {year}')
        if len(months) != 12:
            raise ValueError(f'YEAR_MONTHS_INCOMPLETE: {year}: {len(months)}/12')
        first = months[1]
        for row in months.values():
            o, h, l, c, v = row['ohlcv']
            proof = row.get('proof_id', '')
            if (row.get('source') != 'ls' or row.get('price_basis') in (None, '', 'unknown')
                    or row['price_basis'] != first['price_basis']
                    or len(proof) != 64 or any(c not in '0123456789abcdef' for c in proof)
                    or not all(math.isfinite(x) for x in (o, h, l, c, v))
                    or l <= 0 or h < max(o, c) or l > min(o, c) or v < 0):
                raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {year}: monthly source/basis/proof/OHLCV')
        ordered = [months[m]['ohlcv'] for m in range(1, 13)]
        result.append({'ts': int(datetime(year, 1, 1, tzinfo=UTC).timestamp()),
                       'ohlcv': [ordered[0][0], max(r[1] for r in ordered), min(r[2] for r in ordered),
                                 ordered[-1][3], sum(r[4] for r in ordered)]})
    return result


def require_coverage(timestamps, start, end):
    """Validate every requested year label, separately from monthly validity."""
    years = {datetime.fromtimestamp(ts, UTC).year for ts in timestamps}
    if any(year not in years for year in range(start.year, end.year + 1)):
        raise ValueError('SERIES_INPUT_UNAVAILABLE: overseas index Y requested coverage')


def read_years(path, as_of):
    if path.with_suffix('.csv.recovery-conflict').exists():
        raise ValueError('YEAR_SOURCE_UNVERIFIED: recovery_conflict')
    try:
        root = path.parents[4]
        if not (root / 'shared/market-calendar/market-ledger.json').is_file():
            raise ValueError('historical authority unavailable')
        lines = path.read_text().splitlines()
        rows = []
        proofs = {}
        for line in lines:
            cols = line.split(',')
            if len(cols) != 10:
                raise ValueError('attributed monthly rows required')
            content = hashlib.sha256(','.join(cols[:8]).encode()).hexdigest()
            if hashlib.sha256((content + cols[8]).encode()).hexdigest() != cols[9]:
                raise ValueError('row_hash mismatch')
            if cols[8] not in proofs:
                payload = (root / 'candle-ingestion/row-proofs' / f'{cols[8]}.json').read_bytes()
                if hashlib.sha256(payload).hexdigest() != cols[8]:
                    raise ValueError('proof_id mismatch')
                proof = json.loads(payload)
                for page in proof['provider_proofs']:
                    expected = f"candle-ingestion/provider-raw/{page['response_hash']}.json"
                    if (page['raw_response_ref'] != expected
                            or hashlib.sha256((root / expected).read_bytes()).hexdigest() != page['response_hash']):
                        raise ValueError('provider raw hash mismatch')
                proofs[cols[8]] = proof
            proof = proofs[cols[8]]
            if (proof['coordinate'] != path.relative_to(root).as_posix() or proof['source'] != cols[6]
                    or proof['price_basis'] != cols[7] or content not in proof['row_content_hashes']):
                raise ValueError('proof coordinate/source/basis/content mismatch')
            if not any(p['provider'] == 'ls' and p['endpoint_tr'] == 't3518' and p['http_status'] == 200
                       and p.get('rows_quarantined', 0) == 0 and not p.get('partial_resume_cursor')
                       and p.get('end_proof') is not None
                       and datetime.fromisoformat(p['response_at']).tzinfo is not None
                       and datetime.fromisoformat(p['response_at']).timestamp() >= visible_at(int(cols[0]), '1mo')
                       for p in proof['provider_proofs']):
                raise ValueError('confirmed monthly coverage proof missing')
            rows.append(dict(ts=int(cols[0]), ohlcv=[float(x) for x in cols[1:6]],
                             source=cols[6], price_basis=cols[7], proof_id=cols[8]))
    except (OSError, ValueError, KeyError, TypeError) as exc:
        raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {path.name}: {exc}') from exc
    return closed_years(rows, as_of)
