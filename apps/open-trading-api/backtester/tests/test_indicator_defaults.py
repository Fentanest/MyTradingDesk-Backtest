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


def _generator(params, indicator="macd_divergence", interval='1d'):
    # Daily-and-above keeps the LEAN built-in definitions pinned by the C1 contract;
    # the minute definitions (BT #108) are exercised with interval='1m' explicitly.
    doc = {'version': '1.2', 'metadata': {'name': 'defaults'}, 'strategy': {
        'id': 'defaults', 'indicators': [{'id': indicator, 'alias': 'div', 'params': params}],
        'entry': {'conditions': [{'indicator': 'div', 'operator': 'greater_than', 'value': 0}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(doc), {})
    return LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval=interval, symbol_markets={'005930': 'KOSPI'}))


def test_macd_divergence_omission_matches_explicit_generation_and_warmup():
    explicit = {'fast': 12, 'slow': 26, 'signal': 9, 'pivot_span': 3, 'lookback_bars': 20}
    omitted, supplied = _generator({}, interval='1d'), _generator(explicit, interval='1d')
    assert omitted.schema.indicators[0].params == explicit
    assert omitted._generate_indicator_init() == supplied._generate_indicator_init()
    init, warmup = omitted._generate_indicator_init()
    assert "MovingAverageConvergenceDivergence(12, 26, 9, MovingAverageType.Exponential)" in init
    assert warmup == 45  # full line window: (26 - 1) + 20
    assert IndicatorValidator._calculate_warmup('macd_divergence', {}) == 45
    generated = [ast.parse(g.generate(['005930'], '2026-07-01', '2026-07-02'))
                 for g in (omitted, supplied)]
    # The module docstring contains the generation wall clock.
    assert ast.dump(ast.Module(body=generated[0].body[1:], type_ignores=[])) == ast.dump(
        ast.Module(body=generated[1].body[1:], type_ignores=[]))


def test_minute_macd_divergence_uses_the_fixed_window_definition():
    """BT #108: the minute definition has no LEAN MACD object and warms up on W bars."""
    from kis_backtest.codegen import minute_defs as md
    explicit = {'fast': 12, 'slow': 26, 'signal': 9, 'pivot_span': 3, 'lookback_bars': 20}
    omitted, supplied = _generator({}, interval='1m'), _generator(explicit, interval='1m')
    init, warmup = omitted._generate_indicator_init()
    assert (init, warmup) == supplied._generate_indicator_init()
    assert 'MovingAverageConvergenceDivergence' not in init and "div__closes'] = []" in init
    assert warmup == md.mtd_macd_window(12, 26, 3, 20) == 229
    code = omitted.generate(['005930'], '2026-07-01', '2026-07-02')
    assert 'mtd_macd_divergence(closes, 12, 26, 9, 3, 20)' in code and 'class SessionOBV' in code
    ast.parse(code)


def test_explicit_custom_values_keep_priority_and_invalid_values_fail():
    generator = _generator({'fast': 5, 'slow': 15, 'signal': 4, 'pivot_span': 2, 'lookback_bars': 12}, interval='1d')
    init, warmup = generator._generate_indicator_init()
    assert 'MovingAverageConvergenceDivergence(5, 15, 4, MovingAverageType.Exponential)' in init
    assert warmup == 26  # (15 - 1) + 12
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


@pytest.mark.parametrize('interval', ['1d', '1m'])
@pytest.mark.parametrize('indicator,explicit', DEFAULTS.items())
def test_all_custom_defaults_keep_explicit_init_update_warmup_and_executable_ast(indicator, explicit, interval):
    omitted, supplied = _generator({}, indicator, interval), _generator(explicit, indicator, interval)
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
    """The readiness flag assignment (B6: a flag, never a `continue` that skips prev/history)."""
    return next(n for n in ast.walk(method) if isinstance(n, ast.Assign)
                and any(isinstance(t, ast.Name) and t.id == 'indicators_ready' for t in n.targets)
                and isinstance(n.value, ast.Call) and isinstance(n.value.func, ast.Name)
                and n.value.func.id == 'all'
                and any(isinstance(item, ast.Constant) and item.value == 'IsReady' for item in ast.walk(n.value)))


@pytest.mark.parametrize('indicator,helper', [('higher_tf_ema','higher_ema'), ('higher_tf_rsi_regime','higher_rsi')])
def test_manual_helper_consumes_bar_before_its_readiness_gate(indicator, helper):
    generator = _generator({}, indicator, interval='1d')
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
        if mode == 'strategy_history_input':
            updates = updates.replace("            self.prev_values[symbol]['__custom_price_None'] = price\n", "")
        # Signal evaluation only is gated by the flag; prev/history updates always run.
        evaluation = '\n'.join([textwrap.dedent(generator._generate_condition(schema.entry,'entry')),
            "trace.append((entry_signal, self.indicators[symbol]['counter'], self.prev_values[symbol].get('price')))"])
        sections = [updates, ast.unparse(guard),
                    generator._generate_indicator_values(include_updates=False),
                    'if indicators_ready:\n' + textwrap.indent(textwrap.dedent(evaluation), '    '),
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
    # B6: the price cross history is recorded on every bar, so the first ready bar sees the
    # real previous close (99 -> 101 crosses 100) while a not-ready indicator never feeds
    # a fake previous value (see test_unready_indicator_never_records_previous_value).
    assert trace('current') == ([[],[],[(True,2,99.)]],[98.,99.,101.],[98.,99.,101.])
    assert trace('strategy_history_input') == ([[],[],[(True,0,99.)]],[98.,99.,101.],[None,None,None])


@pytest.mark.parametrize('mutation', [None,'drop_pair','finite_count','nonfinite','unequal','empty','seen','exit','indicator','scripts_missing','scripts_failed'])
def test_required_gate_checks_numeric_evidence_contents(tmp_path, mutation):
    """Shape-only validator fixture; it is never real LEAN execution evidence."""
    import copy
    import subprocess
    import sys
    repo = Path(__file__).resolve().parents[4]
    script = (repo/'scripts/verify-bt-uncover-final.sh').read_text()
    checker = script.split("<<'PY'\n",1)[1].rsplit('\nPY',1)[0]
    multi = {
        'opening_range': dict(high=1.,low=1.,mid=1.,range_pct=0.),
        'rsi_regime': dict(bull=0.,bear=0.), 'macd_divergence': dict(bull=0.,bear=0.),
        'rsi_divergence': dict(bull=0.,bear=0.), 'stochastic_divergence': dict(bull=0.,bear=0.),
        'supercycle_regime': dict(active=0.,score=0.), 'higher_tf_rsi_regime': dict(bull=0.,bear=0.),
        'recent_extrema_band': dict(high_ref=1.,low_ref=1.,high_trigger=1.,low_trigger=1.),
    }
    pairs = {key:[copy.deepcopy(multi.get(key,1.)),copy.deepcopy(multi.get(key,1.))] for key in DEFAULTS}
    finite = {key:len(pair[0]) if isinstance(pair[0],dict) else 1 for key,pair in pairs.items()}
    assert len(pairs)==26 and sum(finite.values())==38
    evidence = dict(pairs=pairs,finite_fields=finite,seen=780,exit_code=0)
    if mutation=='drop_pair': pairs.pop('beta')
    elif mutation=='finite_count': finite['beta']+=1
    elif mutation=='nonfinite': pairs['beta'][0]=float('nan')
    elif mutation=='unequal': pairs['beta'][1]=2.
    elif mutation=='empty': pairs['beta']=[{},{}];finite['beta']=0
    elif mutation=='seen': evidence['seen']=0
    elif mutation=='exit': evidence['exit_code']=1
    elif mutation=='indicator': pairs['unknown']=pairs.pop('beta')
    for stage in ('python','scripts','lean','lean-e2e'):
        (tmp_path/f'{stage}.xml').write_text('<testsuite tests="1"><testcase name="validator-shape-input"/></testsuite>')
    if mutation=='scripts_missing': (tmp_path/'scripts.xml').unlink()
    elif mutation=='scripts_failed': (tmp_path/'scripts.xml').write_text('<testsuite><testcase name="failed-script"><failure/></testcase></testsuite>')
    (tmp_path/'lean-defaults.json').write_text(json.dumps(evidence))
    result = subprocess.run([sys.executable,'-c',checker,str(tmp_path)],cwd=repo,capture_output=True,text=True)
    assert result.returncode == (0 if mutation is None else 1), result.stdout+result.stderr


def test_required_gate_propagates_script_failure_before_real_lean(tmp_path):
    """Run the actual shell gate with a local executable as its stage runner."""
    import os
    import subprocess
    import sys
    repo = Path(__file__).resolve().parents[4]
    runner = tmp_path/'fake-python'
    trace = tmp_path/'stages.jsonl'
    runner.write_text('#!'+sys.executable+'\n'+textwrap.dedent(r'''
        import json, os, sys
        with open(os.environ['D9_GATE_TRACE'], 'a') as stream:
            stream.write(json.dumps(sys.argv[1:])+'\n')
        if 'scripts/tests' in sys.argv:
            raise SystemExit(17)
        if sys.argv[1:3] == ['-m', 'pytest']:
            raise SystemExit(0)
        raise SystemExit(99)
    '''))
    runner.chmod(0o700)
    env = {**os.environ, 'BT_UNCOVER_TEST_PYTHON':str(runner), 'D9_GATE_TRACE':str(trace)}
    result = subprocess.run(['bash', str(repo/'scripts/verify-bt-uncover-final.sh')],
                            cwd=repo, env=env, capture_output=True, text=True)
    calls = [json.loads(line) for line in trace.read_text().splitlines()]
    assert result.returncode == 17, result.stdout+result.stderr
    assert len(calls) == 2
    assert 'apps/open-trading-api/backtester/tests' in calls[0]
    assert 'scripts/tests' in calls[1]
    assert all('apps/open-trading-api/backtester/tests/lean_defaults_numeric_probe.py' not in call for call in calls)
