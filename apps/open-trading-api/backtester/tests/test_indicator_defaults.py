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


def _algorithm_method(code, name):
    algorithm = next(n for n in ast.parse(code).body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    return next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == name)


def _ready_guard(method):
    return next(n for n in ast.walk(method) if isinstance(n, ast.If)
                and isinstance(n.test, ast.UnaryOp) and isinstance(n.test.op, ast.Not)
                and isinstance(n.test.operand, ast.Call) and isinstance(n.test.operand.func, ast.Name)
                and n.test.operand.func.id == 'all'
                and any(isinstance(item, ast.Constant) and item.value == 'IsReady' for item in ast.walk(n.test)))


@pytest.mark.parametrize('indicator,helper', [('higher_tf_ema','higher_ema'), ('higher_tf_rsi_regime','higher_rsi')])
def test_manual_helper_consumes_bar_before_its_readiness_gate(indicator, helper):
    generator = _generator({}, indicator)
    method = _algorithm_method(generator.generate(['005930'],'2025-01-02','2025-01-03'),'OnData')
    gate = _ready_guard(method)
    updates = [node for node in ast.walk(method) if isinstance(node, ast.Call)
               and isinstance(node.func, ast.Attribute) and node.func.attr == 'Update'
               and isinstance(node.func.value, ast.Name) and node.func.value.id == helper]
    assert len(updates) == 1
    assert updates[0].lineno < gate.lineno, (updates[0].lineno, gate.lineno)


def test_us_runtime_benchmark_uses_primary_subscription_properties_and_clock():
    generator = _generator({}, 'beta')
    generator.config.market = 'us'
    method = _algorithm_method(generator.generate(['AAPL'],'2025-01-02','2025-01-03'),'Initialize')
    calls = {node.args[0].id: node for node in ast.walk(method) if isinstance(node, ast.Call)
             and isinstance(node.func, ast.Attribute) and node.func.attr == 'AddData'
             and node.args and isinstance(node.args[0], ast.Name)}
    primary, benchmark = calls['USEquity'], calls['RuntimeBenchmarkData']
    assert len(primary.args) == len(benchmark.args) == 5
    assert ast.dump(primary.args[3]) == ast.dump(benchmark.args[3])
    assert ast.dump(primary.args[4]) == ast.dump(benchmark.args[4])
    properties = {node.targets[0].id: node.value for node in ast.walk(method)
                  if isinstance(node, ast.Assign) and len(node.targets) == 1
                  and isinstance(node.targets[0], ast.Name) and isinstance(node.value, ast.Call)
                  and isinstance(node.value.func, ast.Name) and node.value.func.id == 'SymbolProperties'}
    for key in ('equity_properties','benchmark_properties'):
        assert [ast.literal_eval(arg) for arg in properties[key].args[1:5]] == ['USD',1,0.0001,1]


def test_custom_observed_price_is_separate_from_first_ready_cross_history():
    import copy
    import math
    from datetime import datetime, timedelta
    from types import SimpleNamespace
    document = {'version':'1.2','metadata':{'name':'first ready cross'},'strategy':{'id':'first_ready',
        'indicators':[{'id':'consecutive','alias':'counter','params':{'direction':'up'}},
                      {'id':'sma','alias':'gate','params':{'period':3}}],
        'entry':{'logic':'AND','conditions':[
            {'indicator':'close','operator':'cross_above','value':100},
            {'indicator':'gate','operator':'greater_than','value':0},
            {'indicator':'counter','operator':'greater_than','value':-1}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document),{})
    generator = LeanCodeGenerator(schema,CodeGenConfig(market='us',interval='1m'))
    method = _algorithm_method(generator.generate(['AAPL'],'2025-01-02','2025-01-03'),'OnData')
    gate = _ready_guard(method)
    def program(mode):
        guard = copy.deepcopy(gate)
        updates = generator._generate_indicator_values(updates_only=True)
        if mode == 'legacy_public':
            guard.body.insert(0,ast.parse("self.prev_values[symbol]['price'] = price").body[0])
        elif mode == 'strategy_history_input':
            updates = updates.replace("            self.prev_values[symbol]['__custom_price_None'] = price\n", "")
        sections = [updates, ast.unparse(guard),
                    generator._generate_indicator_values(include_updates=False),
                    generator._generate_condition(schema.entry,'entry'),
                    "trace.append((entry_signal, self.indicators[symbol]['counter'], self.prev_values[symbol].get('price')))",
                    generator._generate_prev_update()]
        body = '\n'.join(textwrap.indent(textwrap.dedent(section),'        ') for section in sections)
        source = 'def evaluate(self, symbol, bar, price):\n    trace = []\n    for _ in [0]:\n'+body+'\n    return trace\n'
        scope = {'math':math}
        exec(compile(source,'<actual generated first-ready blocks>','exec'),scope)
        return scope['evaluate']
    def trace(mode):
        # Readiness is a controlled input; this does not mock or retest SMA arithmetic.
        native = SimpleNamespace(IsReady=False,Current=SimpleNamespace(Value=1.0))
        runtime = SimpleNamespace(indicators={'s':{}},prev_values={'s':{}})
        def native_factory(period):
            assert period == 3
            return native
        exec(compile(textwrap.dedent(generator._generate_indicator_init()[0]),'<actual init>','exec'),
             {'self':runtime,'symbol':'s','SimpleMovingAverage':native_factory})
        evaluate = program(mode)
        results, previous, observed = [], [], []
        for index, (price, ready) in enumerate([(98.,False),(99.,False),(101.,True)]):
            stamp = datetime(2025,1,2,9,30) + timedelta(minutes=index)
            native.IsReady = ready
            bar = SimpleNamespace(Open=price,High=price,Low=price,Close=price,Volume=1.,
                                  Time=stamp,EndTime=stamp)
            results.append(evaluate(runtime,'s',bar,price))
            previous.append(runtime.prev_values['s'].get('price'))
            observed.append(runtime.prev_values['s'].get('__custom_price_None'))
        return results, previous, observed
    assert trace('current') == ([[],[],[(False,2,None)]],[None,None,101.],[98.,99.,101.])
    assert trace('legacy_public') == ([[],[],[(True,2,99.)]],[98.,99.,101.],[98.,99.,101.])
    assert trace('strategy_history_input') == ([[],[],[(False,0,None)]],[None,None,101.],[None,None,None])
