from __future__ import annotations

from pathlib import Path

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader


TEMPLATE_PATH = Path(__file__).resolve().parents[1] / "templates" / "sma_crossover.kis.yaml"


def build_generator(interval: str) -> LeanCodeGenerator:
    schema = StrategyFileLoader.load_schema_with_params(TEMPLATE_PATH)
    return LeanCodeGenerator(
        schema,
        config=CodeGenConfig(market="krx", interval=interval, currency="KRW"),
    )
