from __future__ import annotations

from dataclasses import dataclass
from datetime import date, datetime

from kis_backtest.models.market_data import Bar


@dataclass(frozen=True)
class DomesticMinuteFetchResult:
    trading_date: date
    bars: list[Bar]


def build_fake_domestic_intraday_result(trading_date: date) -> DomesticMinuteFetchResult:
    bars = [
        Bar(
            time=datetime.combine(trading_date, datetime.strptime(value, "%H:%M").time()),
            open=100 + idx,
            high=101 + idx,
            low=99 + idx,
            close=100.5 + idx,
            volume=10 + idx,
        )
        for idx, value in enumerate(["09:00", "09:01", "09:02", "09:03", "09:04", "09:05"])
    ]
    return DomesticMinuteFetchResult(trading_date=trading_date, bars=bars)
