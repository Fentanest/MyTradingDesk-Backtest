from __future__ import annotations

from datetime import UTC, datetime

from lean_backend.service import LeanBacktestService


def seed_daily_cache(service: LeanBacktestService) -> None:
    path = service.data_root / "candle-store" / "krx" / "D" / "005930.csv"
    path.parent.mkdir(parents=True, exist_ok=True)
    rows = [
        (datetime(2024, 5, 1, tzinfo=UTC), 100, 101, 99, 100, 1000),
        (datetime(2024, 5, 2, tzinfo=UTC), 101, 103, 100, 102, 1100),
        (datetime(2024, 5, 3, tzinfo=UTC), 102, 104, 101, 103, 1200),
    ]
    path.write_text(
        "\n".join(f"{int(ts.timestamp())},{o},{h},{l},{c},{v}" for ts, o, h, l, c, v in rows)
        + "\n",
        encoding="utf-8",
    )
