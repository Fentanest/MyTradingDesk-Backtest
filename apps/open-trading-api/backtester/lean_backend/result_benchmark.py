"""Project canonical daily indices for performance reporting, never strategy input."""
import hashlib
import math
from datetime import UTC, date, datetime, timedelta
from zoneinfo import ZoneInfo

from kis_backtest.benchmark import RESULT_BENCHMARKS, interval_timeframe

from .canonical_read import read_canonical_text


async def load(store, data_root, market, start, end, identity=None):
    identity = identity or RESULT_BENCHMARKS[market]
    bars = await store.fetch_index(market=market, symbol=identity["id"], timeframe="D",
                                   start_date=start, end_date=end)
    previous = None
    for bar in bars:
        values = (bar.open, bar.high, bar.low, bar.close, bar.volume)
        if (bar.time.time() != datetime.min.time()
                or previous is not None and bar.time <= previous
                or not all(math.isfinite(v) for v in values)
                or min(values[:4]) <= 0 or bar.volume < 0
                or bar.volume > 0 and not bar.low <= min(bar.open, bar.close) <= max(bar.open, bar.close) <= bar.high):
            raise ValueError("invalid daily benchmark row")
        previous = bar.time
    # Rust report::load_benchmark_curve accepts legacy KR history but requires
    # attributed LS/provider_official US rows and a valid candle_csv row seal.
    if market == "us":
        path = data_root / identity["source"]
        selected = []
        for line in read_canonical_text(path).splitlines():
            cols = line.split(",")
            if (len(cols) != 10 or cols[6:8] != ["ls", "provider_official"]
                    or len(cols[8]) != 64 or any(c not in "0123456789abcdef" for c in cols[8])):
                raise ValueError("unattributed benchmark row")
            content = hashlib.sha256(",".join(cols[:8]).encode()).hexdigest()
            if hashlib.sha256((content + cols[8]).encode()).hexdigest() != cols[9]:
                raise ValueError("benchmark row_hash mismatch")
            stamp = int(cols[0])
            if stamp % 86400:
                raise ValueError("non-midnight benchmark timestamp")
            when = datetime.fromtimestamp(stamp, UTC).replace(tzinfo=None)
            if start <= when.date() <= end:
                selected.append((when, *map(float, cols[1:6])))
        if selected != [(b.time, b.open, b.high, b.low, b.close, b.volume) for b in bars]:
            raise ValueError("canonical benchmark changed during read")
    return bars


# KR regular session [09:00:00, 15:30:00] KST = contracts/domestic-session-contract.json
# `krx_regular_open` (32400) .. `krx_session_close` (55800), same as Rust benchmark_store.
KR_OPEN_SECS = 32400
KR_CLOSE_SECS = 55800
US_OPEN_SECS = 9 * 3600 + 1800
US_CLOSE_SECS = 16 * 3600
_KST = ZoneInfo("Asia/Seoul")
_ET = ZoneInfo("America/New_York")


def _minute_rows(text: str, market: str) -> list[tuple[int, float]]:
    """(epoch, close) rows. v2 rows are hash-checked; US rows must be attributed `ls`."""
    rows = []
    for line in text.splitlines():
        if not line.strip():
            continue
        cols = line.split(",")
        if len(cols) == 10:
            if (len(cols[8]) != 64 or any(c not in "0123456789abcdef" for c in cols[8])
                    or hashlib.sha256((hashlib.sha256(",".join(cols[:8]).encode()).hexdigest()
                                       + cols[8]).encode()).hexdigest() != cols[9]):
                raise ValueError("benchmark row_hash mismatch")
        elif len(cols) != 6:
            raise ValueError("invalid benchmark row")
        if market == "us" and (len(cols) != 10 or cols[6] != "ls"
                               or cols[7] not in ("provider_intraday", "provider_official")):
            raise ValueError("unattributed benchmark row")
        close = float(cols[4])
        if not math.isfinite(close) or close <= 0:
            raise ValueError("invalid benchmark close")
        rows.append((int(cols[0]), close))
    return rows


def _clock_secs(value: str | None) -> int | None:
    raw = (value or "").strip()
    if not raw:
        return None
    parts = raw.split(":")
    if len(parts) not in (2, 3):
        return None
    try:
        h, m = int(parts[0]), int(parts[1])
        s = int(parts[2]) if len(parts) == 3 else 0
    except ValueError:
        return None
    if 0 <= h <= 23 and 0 <= m <= 59 and 0 <= s <= 59:
        return h * 3600 + m * 60 + s
    return None


def regular_session_window_map(data_root, market: str) -> dict[date, tuple[int, int]]:
    """Confirmed open regular-session windows from `market-ledger.json` (D546).

    Exact mirror of Rust `index_minute_session::regular_session_window_map`:
    `boundary_overrides.windows[window_code == "regular"]` takes priority,
    falling back to `holiday_observation.kind == "early_close"`.
    """
    import json
    from pathlib import Path
    path = Path(data_root) / "shared/market-calendar/market-ledger.json"
    if not path.is_file():
        return {}
    try:
        ledger = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    is_us = market.strip().lower() == "us"
    default_open = US_OPEN_SECS if is_us else KR_OPEN_SECS
    windows: dict[date, tuple[int, int]] = {}
    for entry in ledger.get("entries") or []:
        if not isinstance(entry, dict):
            continue
        target = (entry.get("market") == "us" and entry.get("venue") == "regular") if is_us else (
            entry.get("market") == "kr" and entry.get("venue") == "krx")
        if not target or entry.get("basis") != "confirmed" or entry.get("state") != "confirmed_open":
            continue
        raw_date = str(entry.get("date") or "").replace("-", "")
        if len(raw_date) != 8 or not raw_date.isdigit():
            continue
        try:
            day = date(int(raw_date[:4]), int(raw_date[4:6]), int(raw_date[6:8]))
        except ValueError:
            continue
        window = None
        overrides = entry.get("boundary_overrides")
        if isinstance(overrides, dict):
            for item in overrides.get("windows") or []:
                if isinstance(item, dict) and item.get("window_code") == "regular":
                    lo, hi = _clock_secs(item.get("start")), _clock_secs(item.get("end"))
                    if lo is not None and hi is not None and lo < hi:
                        window = (lo, hi)
                        break
        if window is None:
            obs = entry.get("holiday_observation")
            if isinstance(obs, dict) and obs.get("kind") == "early_close":
                hi = _clock_secs(obs.get("regular_close_local"))
                if hi is not None:
                    window = (default_open, hi)
        if window is not None:
            windows[day] = window
    return windows


def filter_regular_session(
    market: str,
    rows: list[tuple[int, float]],
    timeframe_minutes: int = 1,
    windows: dict[date, tuple[int, int]] | None = None,
) -> list[tuple[int, float]]:
    """Same predicate as Rust `index_minute_session::is_regular_index_minute_bar_with_calendar`.

    - `us`: ET weekday, interval overlap `start < regular_close and end > regular_open`
      (`end = wire_end`, `start = end - timeframe_minutes * 60`).
    - `krx`: KST weekday, `regular_open <= start <= regular_close`.
    """
    is_us = market.strip().lower() == "us"
    zone = _ET if is_us else _KST
    default_window = (US_OPEN_SECS, US_CLOSE_SECS) if is_us else (KR_OPEN_SECS, KR_CLOSE_SECS)
    bar_secs = timeframe_minutes * 60
    overrides = windows or {}
    kept = []
    for ts, close in rows:
        local = datetime.fromtimestamp(ts, zone)
        if local.weekday() >= 5:
            continue
        lo, hi = overrides.get(local.date(), default_window)
        sec = local.hour * 3600 + local.minute * 60 + local.second
        inside = ((sec - bar_secs) < hi and sec > lo) if is_us else (lo <= sec <= hi)
        if inside:
            kept.append((ts, close))
    return kept


def align_to_equity_bars(
    market: str,
    bar_secs: int,
    rows: list[tuple[int, float]],
    windows: dict[date, tuple[int, int]] | None = None,
) -> list[tuple[int, float]]:
    """US end label -> equity start label; KR start label -> equity end label (regular close stays)."""
    is_us = market.strip().lower() == "us"
    overrides = windows or {}
    aligned: dict[int, float] = {}
    for ts, close in sorted(rows):
        if is_us:
            ts -= bar_secs
        else:
            local = datetime.fromtimestamp(ts, _KST)
            close_secs = overrides.get(local.date(), (KR_OPEN_SECS, KR_CLOSE_SECS))[1]
            sec = local.hour * 3600 + local.minute * 60 + local.second
            if sec < close_secs:
                ts += bar_secs
        aligned[ts] = close
    return sorted(aligned.items())


def load_intraday(data_root, market, interval, start, end, identity):
    """Minute comparison curve `{RFC3339 key: pct}` or None (D537 '-': missing/sparse/stale).

    Mirrors Rust `load_benchmark_curve_for_interval` + `index_minute_session`:
    stored regular-session rows only (D546 early-close aware), nothing interpolated or invented.
    """
    timeframe = interval_timeframe(interval)
    if timeframe in (None, "D") or identity is None:
        return None
    path = data_root / identity["source"]
    if not path.exists():
        return None
    rows = _minute_rows(read_canonical_text(path), market)
    zone = _ET if market == "us" else _KST
    minutes = int(timeframe[:-1])
    windows = regular_session_window_map(data_root, market)
    aligned = align_to_equity_bars(
        market,
        minutes * 60,
        filter_regular_session(market, rows, minutes, windows),
        windows,
    )
    points = []
    for ts, close in aligned:
        local = datetime.fromtimestamp(ts, zone)
        if start <= local.date() <= end:
            points.append((local.isoformat(), local.date(), close))
    if len(points) < 2 or points[-1][1] < end - timedelta(days=14):
        return None
    base = points[0][2]
    return {key: round((close - base) / base * 100, 4) for key, _, close in points}
