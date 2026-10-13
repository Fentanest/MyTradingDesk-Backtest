from __future__ import annotations

from lean_service_backtest_intraday_charts_support import build_fake_intraday_charts
from lean_service_backtest_intraday_orders_support import build_fake_intraday_orders


def build_fake_intraday_charts_orders() -> dict[str, object]:
    return {
        "charts": build_fake_intraday_charts(),
        "orders": build_fake_intraday_orders(),
    }
