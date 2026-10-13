"""F07 single YAML: scoped LEAN updates and the generated bool expression."""
import json
from pathlib import Path
from types import SimpleNamespace

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader


def test_candlestick_u10a_scoped_yaml_bool():
    root = Path(__file__).resolve().parents[4]
    fixture = root / 'contracts/strategy/fixtures'
    schema = StrategyFileLoader.load_schema_with_params((fixture / 'f07-u10a.kis.yaml').read_text(), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d'))
    cond = schema.entry
    assert (cond.series_target, cond.series_timeframe, cond.candle_reference) == ('kospi', '1d', 'last_closed')
    code = gen.generate(['005930'], '2026-01-02', '2026-03-31')
    compile(code, '<generated LEAN>', 'exec')
    assert "self.candlesticks[symbol]['neutral'].Update(strade_bar)" in code
    assert "self.candlesticks[symbol]['neutral'].Update(trade_bar)" not in code
    assert 'Doji("neutral")' in code
    # Readiness belongs to the condition; an unused longer-lookback pattern
    # must not postpone this doji's first-ready bar.
    assert 'all(p.IsReady for p in self.candlesticks' not in code
    case = json.loads((fixture / 'f07-u10a.json').read_text())['cases'][0]
    expression = gen._generate_candlestick_condition(cond, 'probe').strip()
    actual = []
    for i, signal in enumerate(case['signals']):
        instance = SimpleNamespace(candlesticks={'SYNTH': {'neutral': SimpleNamespace(IsReady=i+1 >= case['first_ready'])}})
        values = {'self': instance, 'symbol': 'SYNTH', 'neutral_signal': signal}
        exec(expression, values)
        actual.append(values['probe_signal'])
    expected = [i+1 >= case['first_ready'] and v > 0 for i,v in enumerate(case['signals'])]
    assert actual == expected
    # The required cross-engine comparison runs with the Rust result artifact.
    import os
    rust_output = os.environ.get('MTD_U10A_BOOL_OUTPUT')
    if rust_output:
        assert actual == json.loads(Path(rust_output).read_text())
    # Same declared scope, N source bars back; history includes the current bar.
    cond.candle_reference = 'closed_offset'
    cond.candle_offset_bars = 1
    offset_gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d'))
    offset_code = offset_gen.generate(['005930'], '2026-01-02', '2026-03-31')
    compile(offset_code, '<generated offset LEAN>', 'exec')
    assert "_bar_ago(symbol, 'neutral_signal', 2)" in offset_code
    assert "_push_history(symbol, 'neutral_signal', self.candlesticks[symbol]['neutral'].Current.Value)" in offset_code
