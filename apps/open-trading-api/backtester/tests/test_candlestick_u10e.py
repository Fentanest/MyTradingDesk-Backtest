"""U38 generated code executes offline; native LEAN classes are isolated test doubles.
The native double supplies independently checked fixture signals. Generated project
rules compute from OHLC; generated Tasuki adapter filters unmasked native signals.
"""
import ast
import json
import os
import textwrap
from decimal import Decimal
from pathlib import Path
from types import SimpleNamespace

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY
from kis_backtest.file.loader import StrategyFileLoader


def test_u10e_generated_offline_trace():
    root = Path(__file__).resolve().parents[4]
    fixture = root / 'contracts/strategy/fixtures'
    cases = json.loads((fixture / 'f07-u10e.json').read_text())['cases']
    schema = StrategyFileLoader.load_schema_with_params((fixture / 'f07-u10e.kis.yaml').read_text(), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d'))
    code = gen.generate(['005930'], '2026-01-02', '2026-03-31')
    tree = ast.parse(code)
    assert len(CANDLESTICK_REGISTRY) == 66
    assert not any(p.lean_unsupported for p in CANDLESTICK_REGISTRY.values())
    # Execute the actual generated helper definitions and standard-library imports.
    helpers = [n for n in tree.body if
               isinstance(n, ast.ClassDef) and n.name in {'_DirectionalPattern', '_EqualPairPattern', 'MatchingHigh', 'TweezerTop', 'TweezerBottom'}
               or isinstance(n, ast.ImportFrom) and n.module in {'collections', 'decimal', 'types'}]
    env = {}
    exec(compile(ast.Module(body=helpers, type_ignores=[]), '<generated U10E helpers>', 'exec'), env)
    imports = next(n for n in tree.body if isinstance(n, ast.ImportFrom) and n.module == 'QuantConnect.Indicators.CandlestickPatterns')
    assert {n.name for n in imports.names} == {'StalledPattern', 'TasukiGap', 'GapSideBySideWhite', 'Counterattack', 'BeltHold'}
    traces = {}
    for case, cond in zip(cases, schema.entry.conditions):
        id = case['id']
        assert cond.candlestick == id
        assert CANDLESTICK_REGISTRY[id].lean_class == case['lean_class']
        init, warmup = IndicatorValidator.get_candlestick_init_code(id, id)
        assert warmup == case['first_ready']
        if id not in {'matching_high', 'tweezer_top', 'tweezer_bottom'}:
            class NativeFixture:
                def __init__(self, name):
                    self.Current = SimpleNamespace(Value=Decimal(0))
                    self.IsReady = False
                    self.index = 0

                def Update(self, bar):
                    self.Current.Value = Decimal(case['raw_signals'][self.index])
                    self.index += 1
                    self.IsReady = self.index >= case['first_ready']
            env[case['lean_class']] = NativeFixture
        # Constructor is extracted from generated Initialize, not rebuilt in test.
        assignment = next(n for n in ast.walk(tree) if isinstance(n, ast.Assign)
                          and len(n.targets) == 1 and ast.unparse(n.targets[0]) == f"self.candlesticks[symbol]['{id}']")
        instance = SimpleNamespace(candlesticks={'SYNTH': {}})
        env.update(self=instance, symbol='SYNTH')
        exec(compile(ast.Module(body=[assignment], type_ignores=[]), '<generated init>', 'exec'), env)
        indicator = instance.candlesticks['SYNTH'][id]
        update = next(n for n in ast.walk(tree) if isinstance(n, ast.Expr) and isinstance(n.value, ast.Call)
                      and ast.unparse(n.value) == f"self.candlesticks[symbol]['{id}'].Update(trade_bar)")
        values = next(n for n in ast.walk(tree) if isinstance(n, ast.Assign)
                      and ast.unparse(n.targets[0]) == id+'_signal')
        condition = ast.parse(textwrap.dedent(gen._generate_candlestick_condition(cond, 'probe')))
        step = compile(ast.Module(body=[update, values]+condition.body, type_ignores=[]), '<generated step>', 'exec')
        signals, bools, readiness = [], [], []
        for row in case['ohlc']:
            env['trade_bar'] = SimpleNamespace(**dict(zip(('Open','High','Low','Close'), map(lambda v: Decimal(str(v)), row))))
            exec(step, env)
            signals.append(int(indicator.Current.Value))
            bools.append(env['probe_signal'])
            readiness.append(bool(indicator.IsReady))
        assert signals == case['signals'], id
        assert readiness == [i+1 >= case['first_ready'] for i in range(len(signals))], id
        assert bools == [ready and signal != 0 for ready,signal in zip(readiness,signals)], id
        traces[id] = dict(signals=signals, first_ready=readiness.index(True)+1, bools=bools)
    rust_path = os.environ.get('MTD_U10E_TRACE_OUTPUT')
    if rust_path:
        assert traces == json.loads(Path(rust_path).read_text())
    output = os.environ.get('MTD_U10E_LEAN_TRACE_OUTPUT')
    if output:
        Path(output).write_text(json.dumps(traces, indent=2)+'\n')
