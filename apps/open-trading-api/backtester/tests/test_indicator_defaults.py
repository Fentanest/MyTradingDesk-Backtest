"""Verified custom defaults preserve explicit LEAN generation and validation."""
import ast
import json
import textwrap
from pathlib import Path

import pytest
import yaml

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.file.loader import StrategyFileLoader


def _generator(params, indicator="macd_divergence"):
    doc = {'version': '1.2', 'metadata': {'name': 'defaults'}, 'strategy': {
        'id': 'defaults', 'indicators': [{'id': indicator, 'alias': 'div', 'params': params}],
        'entry': {'conditions': [{'indicator': 'div', 'operator': 'greater_than', 'value': 0}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(doc), {})
    return LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1m', symbol_markets={'005930': 'KOSPI'}))


def test_macd_divergence_omission_matches_explicit_generation_and_warmup():
    explicit = {'fast': 12, 'slow': 26, 'signal': 9, 'pivot_span': 3, 'lookback_bars': 20}
    omitted, supplied = _generator({}), _generator(explicit)
    assert omitted.schema.indicators[0].params == explicit
    assert omitted._generate_indicator_init() == supplied._generate_indicator_init()
    init, warmup = omitted._generate_indicator_init()
    assert "self.MACD(symbol, 12, 26, 9)" in init
    assert warmup == 63  # 26 + 9 + 20 + 2*3 + 2
    assert IndicatorValidator._calculate_warmup('macd_divergence', {}) == 63
    generated = [ast.parse(g.generate(['005930'], '2026-07-01', '2026-07-02'))
                 for g in (omitted, supplied)]
    # The module docstring contains the generation wall clock.
    assert ast.dump(ast.Module(body=generated[0].body[1:], type_ignores=[])) == ast.dump(
        ast.Module(body=generated[1].body[1:], type_ignores=[]))


def test_explicit_custom_values_keep_priority_and_invalid_values_fail():
    generator = _generator({'fast': 5, 'slow': 15, 'signal': 4, 'pivot_span': 2, 'lookback_bars': 12})
    init, warmup = generator._generate_indicator_init()
    assert 'self.MACD(symbol, 5, 15, 4)' in init
    assert warmup == 37  # 15 + 4 + 12 + 2*2 + 2
    for values in ({'fast': 'bad'}, {'slow': 0}):
        with pytest.raises(ValueError):
            _generator(values)
    assert not IndicatorValidator.validate('not_an_indicator', {}).is_valid


def test_unverified_or_differing_defaults_still_require_explicit_values():
    for indicator in ('sma', 'ema', 'rsi', 'macd', 'adaptive_exit', 'returns', 'time_window_guard'):
        result = IndicatorValidator.validate(indicator, {})
        assert not result.is_valid, indicator
        assert any('필수 파라미터' in error.message for error in result.errors), indicator


# Fixed input reviewed with F04; never derive expected defaults from the code under test.
DEFAULTS = json.loads((Path(__file__).parent / 'fixtures/indicator_defaults.json').read_text())
assert len(DEFAULTS) == 26


@pytest.mark.parametrize('indicator,explicit', DEFAULTS.items())
def test_all_custom_defaults_keep_explicit_init_update_warmup_and_executable_ast(indicator, explicit):
    omitted, supplied = _generator({}, indicator), _generator(explicit, indicator)
    assert omitted.schema.indicators[0].params == explicit
    # These formulas own primitive/dict results; no native-object Update loop.
    assert omitted._get_tradebar_indicator_aliases() == ([], [])
    assert supplied._get_tradebar_indicator_aliases() == ([], [])
    assert IndicatorValidator.validate(indicator, {}).is_valid
    init_a, warmup_a = omitted._generate_indicator_init()
    init_b, warmup_b = supplied._generate_indicator_init()
    assert warmup_a == warmup_b and warmup_a > 0
    assert ast.dump(ast.parse(textwrap.dedent(init_a))) == ast.dump(ast.parse(textwrap.dedent(init_b)))
    for updates in (False, True):
        a = ast.parse(textwrap.dedent(omitted._generate_indicator_values(updates_only=updates)))
        b = ast.parse(textwrap.dedent(supplied._generate_indicator_values(updates_only=updates)))
        assert ast.dump(a) == ast.dump(b)
    modules = [ast.parse(g.generate(['005930'], '2025-01-02', '2025-01-03')) for g in (omitted, supplied)]
    assert ast.dump(ast.Module(body=modules[0].body[1:], type_ignores=[])) == ast.dump(
        ast.Module(body=modules[1].body[1:], type_ignores=[]))
