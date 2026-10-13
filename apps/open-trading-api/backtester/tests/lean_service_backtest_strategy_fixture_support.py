from __future__ import annotations

from pathlib import Path


def read_fake_strategy_yaml(strategy_id: str) -> str:
    assert strategy_id == "sma_crossover"
    return Path(__file__).resolve().parents[1].joinpath("templates", "sma_crossover.kis.yaml").read_text(
        encoding="utf-8"
    )
