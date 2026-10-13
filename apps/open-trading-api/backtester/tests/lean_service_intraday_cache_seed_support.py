from __future__ import annotations

from datetime import UTC, datetime

from lean_backend.service import LeanBacktestService


def seed_intraday_minute_cache(service: LeanBacktestService) -> None:
    path = service.data_root / "candle-store" / "krx" / "1m" / "005930.csv"
    path.parent.mkdir(parents=True, exist_ok=True)
    rows = [
        (
            datetime(2024, 5, 1, 0, minute, tzinfo=UTC),
            100 + minute,
            101 + minute,
            99 + minute,
            101 + minute,
            10,
        )
        for minute in range(6)
    ]
    path.write_text(
        "\n".join(
            f"{int(ts.timestamp())},{o},{h},{l},{c},{v}"
            for ts, o, h, l, c, v in rows
        )
        + "\n",
        encoding="utf-8",
    )
