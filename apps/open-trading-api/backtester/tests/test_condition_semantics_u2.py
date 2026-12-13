"""Same F02/F05 input and exact signal expectations as Rust graph/legacy."""
import math
import textwrap
from pathlib import Path
from types import SimpleNamespace

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.core.schema import ConditionSchema
from kis_backtest.file.loader import StrategyFileLoader

FIXTURES = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'

@pytest.mark.parametrize('name', ['F02-rhs-operator', 'F05-first-cross'])
def test_fixture_generated_signals(name):
    source = (FIXTURES / f'{name}.kis.yaml').read_text()
    raw = yaml.safe_load(source)
    schema = StrategyFileLoader.load_schema_from_string(source)
    gen = LeanCodeGenerator(schema, CodeGenConfig())
    conditions = schema.entry.conditions
    spec = raw['metadata']['u2']
    history, previous = {}, {}
    stub = SimpleNamespace(prev_values={'s': previous}, indicators={'s': {}})
    stub._bar_ago = lambda symbol, var, back: history[var][-back] if len(history.get(var, [])) >= back else None
    for bar, close in enumerate(spec['close']):
        values = {'close': float('nan') if close == 'missing' else close, 'price': float('nan') if close == 'missing' else close,
                  'open': spec['open'], 'volume': spec['volume'][bar]}
        locals_ = {'self': stub, 'symbol': 's', 'math': math, 'price': values['price'], 'ma': values['price'], 'bar': SimpleNamespace(Close=values['price'], Open=100, High=101, Low=80, Volume=values['volume'])}
        for index, cond in enumerate(conditions):
            code = gen._generate_single_condition(cond, 'signal')
            exec(textwrap.dedent(code), locals_)
            assert locals_['signal_signal'] is spec['expected'][bar][index], (name, bar, index, code)
        exec(textwrap.dedent(gen._generate_prev_update()), locals_)
        for alias, value in values.items():
            _, var = gen._get_indicator_code(alias)
            history.setdefault(var, []).append(value) if alias != 'close' else None

@pytest.mark.parametrize('extra, code', [
    ({'operator': 'mystery'}, 'OPERATOR_UNSUPPORTED'),
    ({'operator': 'between'}, 'OPERATOR_BETWEEN_UNRESOLVED'),
    ({'compare_scalar': 0, 'compare_operation': 'div'}, 'COMPARE_DIV_ZERO'),
    ({'compare_operation': 'pow'}, 'COMPARE_OPERATION_INVALID'),
    ({'value': 100}, 'RHS_AMBIGUOUS'),
])
def test_startup_errors(extra, code):
    raw = yaml.safe_load((FIXTURES / 'F02-rhs-operator.kis.yaml').read_text())
    cond = raw['strategy']['entry']['conditions'][0]
    cond.update(extra)
    with pytest.raises(ValueError, match=code):
        StrategyFileLoader.load_schema_from_string(yaml.safe_dump(raw))
    with pytest.raises(ValueError, match=code):
        ConditionSchema(**cond)
