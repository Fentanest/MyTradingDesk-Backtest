"""One U10D YAML: generated LEAN expression versus graph and real legacy path."""
import json
import os
from pathlib import Path
from types import SimpleNamespace

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY
from kis_backtest.file.loader import StrategyFileLoader


def test_candlestick_u10d_yaml_graph_legacy_bool():
    fixture = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'
    schema = StrategyFileLoader.load_schema_with_params((fixture / 'f07-u10d.kis.yaml').read_text(), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d'))
    cond = schema.entry
    assert (cond.series_target, cond.series_timeframe, cond.candle_reference, cond.candle_offset_bars) == ('self', '1d', 'closed_offset', 1)
    code = gen.generate(['005930'], '2026-01-02', '2026-03-31')
    compile(code, '<generated LEAN U10D>', 'exec')
    assert 'ThreeLineStrike("reversal")' in code
    assert "_bar_ago(symbol, 'reversal_signal', 2)" in code
    assert "_push_history(symbol, 'reversal_signal', self.candlesticks[symbol]['reversal'].Current.Value)" in code
    cases = json.loads((fixture / 'f07-u10d.json').read_text())['cases']
    for case in cases:
        assert CANDLESTICK_REGISTRY[case['id']].lean_class == case['lean_class']
    # Both IDs use the same bidirectional LEAN constructor; signal selects direction.
    from kis_backtest.codegen.validator import IndicatorValidator
    for pattern in ('rising_three_methods', 'falling_three_methods'):
        init, _ = IndicatorValidator.get_candlestick_init_code(pattern, 'methods')
        assert init == 'methods = RiseFallThreeMethods("methods")'
    case = cases[0]
    expression = gen._generate_candlestick_condition(cond, 'probe').strip()
    actual = []
    history = []

    def bar_ago(symbol, alias, count):
        assert (symbol, alias, count) == ('SYNTH', 'reversal_signal', 2)
        return history[-count] if len(history) >= count else None

    for i, signal in enumerate(case['signals']):
        history.append(signal)
        instance = SimpleNamespace(
            candlesticks={'SYNTH': {'reversal': SimpleNamespace(IsReady=i+1 >= case['first_ready'])}},
            _bar_ago=bar_ago,
        )
        values = {'self': instance, 'symbol': 'SYNTH'}
        exec(expression, values)
        actual.append(values['probe_signal'])
    assert actual == [i >= case['first_ready'] and case['signals'][i-1] > 0 for i in range(len(history))]
    rust_output = os.environ.get('MTD_U10D_BOOL_OUTPUT')
    if rust_output:
        rust = json.loads(Path(rust_output).read_text())
        assert actual == rust['graph'] == rust['legacy']
