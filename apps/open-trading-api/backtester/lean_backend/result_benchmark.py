"""Project canonical daily indices for performance reporting, never strategy input."""
import hashlib
import math
from datetime import UTC, datetime

from kis_backtest.benchmark import RESULT_BENCHMARKS


async def load(store, data_root, market, start, end):
    identity = RESULT_BENCHMARKS[market]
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
        if path.with_suffix(".csv.recovery-conflict").exists():
            raise ValueError("benchmark recovery_conflict")
        selected = []
        for line in path.read_text().splitlines():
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
