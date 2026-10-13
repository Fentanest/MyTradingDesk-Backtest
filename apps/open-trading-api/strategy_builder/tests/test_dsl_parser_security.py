"""상류 b4e6249의 DSL 완전 소비 계약."""

from __future__ import annotations

import pytest

from strategy_core.dsl.parser import StrategyDSLParser


def test_parser_rejects_trailing_tokens() -> None:
    with pytest.raises(SyntaxError, match="Unexpected token"):
        StrategyDSLParser().parse("rsi(14) > 30 trailing")


def test_parser_accepts_fully_consumed_expression() -> None:
    assert StrategyDSLParser().parse("rsi(14) > 30") is not None
