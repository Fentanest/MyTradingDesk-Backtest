"""LEAN 17744 KnowSureThing.cs exposes SignalLine, not Signal."""
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader


def test_kst_signal_generated_property():
    schema = StrategyFileLoader.load_schema_with_params('''
version: '1.1'
metadata: {name: KST signal}
strategy:
  id: kst_signal
  indicators:
    - id: kst
      alias: kst_signal
      output: signal
      params: {roc1: 10, roc2: 15, roc3: 20, roc4: 30}
  entry:
    logic: AND
    conditions:
      - {indicator: kst_signal, operator: greater_than, value: 0}
''', {})
    code = LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1d")).generate(
        ["005930"], "2026-01-02", "2026-03-31")
    assert "['kst_signal'].SignalLine.Current.Value" in code
