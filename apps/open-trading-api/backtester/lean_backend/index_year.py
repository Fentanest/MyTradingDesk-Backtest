"""U35 consumption only; Rust copy: src/index_year.rs. Never persists Y rows."""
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
    if path.with_suffix('.csv.recovery-conflict').exists():
        raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {path.name}: recovery_conflict')
    try:
        rows = []
        for line in path.read_text().splitlines():
            cols = line.split(',')
            if len(cols) < 6:
                raise ValueError('monthly row columns')
            rows.append(dict(ts=int(cols[0]), ohlcv=[float(x) for x in cols[1:6]]))
    except (OSError, ValueError) as exc:
        raise ValueError(f'YEAR_SOURCE_UNVERIFIED: {path.name}: {exc}') from exc
    return years_from_months(rows)
