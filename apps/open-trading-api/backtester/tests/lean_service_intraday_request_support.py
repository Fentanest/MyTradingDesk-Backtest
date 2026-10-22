from __future__ import annotations

from pathlib import Path

from lean_backend.schemas import BacktestRunRequest


def build_intraday_yaml_request() -> BacktestRunRequest:
    yaml_content = Path(__file__).resolve().parents[1].joinpath("templates", "momentum.kis.yaml").read_text(
        encoding="utf-8"
    )
    return BacktestRunRequest(
        yaml_content=yaml_content,
        symbols=["005930"],
        start_date="2024-05-01",
        end_date="2024-05-01",
        interval="5m",
        initial_capital=100_000_000,
        broker="kiwoom",
        mode="vps",
    )
