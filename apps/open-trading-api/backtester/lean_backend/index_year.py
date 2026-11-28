"""U35 consumption only; Rust copy: src/index_year.rs. Never persists Y rows."""
import math
from datetime import UTC, datetime

from .canonical_read import read_canonical_text


def years_from_months(rows):
    """Y bars from received monthly rows; only calculation meaning is checked."""
    years = {}
    for row in rows:
        day = datetime.fromtimestamp(row['ts'], UTC)
        o, h, l, c, v = row['ohlcv']
        if not all(math.isfinite(x) for x in (o, h, l, c, v)) or l <= 0 or h < max(o, c) or l > min(o, c) or v < 0:
            raise ValueError(f'YEAR_PRICE_INVALID: {day.year}-{day.month}: monthly OHLCV')
        months = years.setdefault(day.year, {})
        if day.month in months:
            raise ValueError(f'YEAR_MONTHS_DUPLICATE: {day.year}-{day.month}')
        months[day.month] = row
    result = []
    for year, months in sorted(years.items()):
        ordered = [months[m]['ohlcv'] for m in sorted(months)]
        result.append({'ts': int(datetime(year, 1, 1, tzinfo=UTC).timestamp()),
                       'ohlcv': [ordered[0][0], max(r[1] for r in ordered), min(r[2] for r in ordered),
                                 ordered[-1][3], sum(r[4] for r in ordered)]})
    return result


def read_years(path):
    """Read received monthly rows (six or ten columns); no ledger or proof is consulted."""
    try:
        rows = []
        for line in read_canonical_text(path).splitlines():
            cols = line.split(',')
            if len(cols) < 6:
                raise ValueError('monthly row columns')
            rows.append(dict(ts=int(cols[0]), ohlcv=[float(x) for x in cols[1:6]]))
    except FileNotFoundError as exc:
        if str(exc.filename) == str(path):
            raise  # Only this monthly source's absence is an unavailable series.
        raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {path.name}: {exc}') from exc
    except (OSError, ValueError) as exc:
        raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {path.name}: {exc}') from exc
    return years_from_months(rows)
