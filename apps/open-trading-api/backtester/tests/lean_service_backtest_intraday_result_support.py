from __future__ import annotations

from pathlib import Path

from lean_service_backtest_intraday_charts_orders_support import build_fake_intraday_charts_orders
from lean_service_backtest_intraday_statistics_support import build_fake_intraday_statistics
from lean_service_backtest_result_writer import write_fake_algorithm_payload


def write_fake_intraday_algorithm_result(output_dir: Path) -> None:
    payload = build_fake_intraday_charts_orders()
    payload["statistics"] = build_fake_intraday_statistics()
    write_fake_algorithm_payload(output_dir, payload)
