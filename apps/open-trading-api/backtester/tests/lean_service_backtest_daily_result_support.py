from __future__ import annotations

from pathlib import Path

from lean_service_backtest_daily_charts_orders_support import build_fake_daily_charts_orders
from lean_service_backtest_daily_statistics_support import build_fake_daily_statistics
from lean_service_backtest_result_writer import write_fake_algorithm_payload


def write_fake_algorithm_result(output_dir: Path) -> None:
    payload = build_fake_daily_charts_orders()
    payload["statistics"] = build_fake_daily_statistics()
    write_fake_algorithm_payload(output_dir, payload)
