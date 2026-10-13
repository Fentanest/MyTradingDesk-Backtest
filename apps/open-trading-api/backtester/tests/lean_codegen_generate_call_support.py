from __future__ import annotations

from kis_backtest.codegen.generator import LeanCodeGenerator


def generate_code(generator: LeanCodeGenerator) -> str:
    return generator.generate(["005930"], "2024-01-01", "2024-03-31", 100_000_000)
