from __future__ import annotations

from lean_service_backtest_daily_charts_support import build_fake_daily_charts
from lean_service_backtest_daily_orders_support import build_fake_daily_orders


def build_fake_daily_charts_orders() -> dict[str, object]:
    return {
        "charts": build_fake_daily_charts(),
        "orders": build_fake_daily_orders(),
    }
