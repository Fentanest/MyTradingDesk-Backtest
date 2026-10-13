from __future__ import annotations

from kis_backtest.file.schema import StrategyConfig


def validate_strategy(payload: dict[str, object]) -> StrategyConfig:
    return StrategyConfig.model_validate(payload)
