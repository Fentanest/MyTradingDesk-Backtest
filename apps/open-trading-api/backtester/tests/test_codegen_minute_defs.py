"""BT #108: the LEAN generator emits the Rust minute definitions for the primary minute series only."""
import ast

import pytest
import yaml

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

DOC = {
    'version': '1.2', 'metadata': {'name': 'minute defs'},
    'strategy': {
        'id': 'minute_defs',
        'indicators': [
            {'id': 'obv', 'alias': 'obv_min'},
            {'id': 'obv', 'alias': 'obv_day'},
            {'id': 'rsi_divergence', 'alias': 'rdiv', 'params': {}},
            {'id': 'stochastic_divergence', 'alias': 'sdiv', 'params': {}},
            {'id': 'higher_tf_ema', 'alias': 'htf', 'params': {'group_bars': 5, 'period': 20}},
        ],
        'entry': {'logic': 'AND', 'conditions': [
            {'indicator': 'obv_min', 'operator': 'greater_than', 'value': 0},
            {'indicator': 'obv_day', 'operator': 'greater_than', 'value': 0,
             'series_target': 'self', 'series_timeframe': '1d'},
            {'indicator': 'rdiv', 'output': 'bull', 'operator': 'greater_than', 'value': 0},
            {'indicator': 'sdiv', 'output': 'bull', 'operator': 'greater_than', 'value': 0},
            {'indicator': 'htf', 'operator': 'greater_than', 'value': 0},
        ]},
    },
}


def _code(market, interval):
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(DOC), {})
    generator = LeanCodeGenerator(schema, CodeGenConfig(market=market, interval=interval, currency='KRW' if market == 'krx' else 'USD'))
    return generator.generate(['005930' if market == 'krx' else 'AAPL'], '2026-07-01', '2026-07-02')


@pytest.mark.parametrize('market,us', [('krx', 'False'), ('us', 'True')])
def test_minute_primary_series_uses_rust_definitions_and_daily_obv_keeps_lean_builtin(market, us):
    code = _code(market, '5m')
    ast.parse(code)
    shift = 5 if us == 'True' else 0  # US minute bars are end-labelled in LEAN; KR needs no shift
    assert f"self.indicators[symbol]['obv_min'] = SessionOBV({us}, {shift})" in code
    assert "OnBalanceVolume()" in code  # obv@1d keeps the daily definition
    assert "self.indicators[symbol]['obv_day'] = SessionOBV" not in code
    assert "mtd_rsi_divergence(closes, 14, 3, 20)" in code
    assert f"MinuteHigherTf({us}, 5, 60, {shift})" in code


def test_daily_strategy_does_not_embed_minute_definitions():
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(DOC), {})
    code = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d', currency='KRW')).generate(
        ['005930'], '2026-07-01', '2026-07-02')
    assert 'SessionOBV' not in code and 'minute_defs.py' not in code
    assert "OnBalanceVolume()" in code
