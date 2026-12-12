"""BT #90 LEAN side: readiness flags, fractional cash, per-symbol sleeves, stop-loss gap fills."""
import ast
import math
import textwrap
from types import SimpleNamespace

import yaml
from kis_backtest.codegen.execution import PROFILES, execution_fill_price
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.file.loader import StrategyFileLoader

KRX = {'market': 'KOSPI', 'product': 'STOCK'}


class Symbol(str):
    @property
    def Value(self):
        return str(self)


def strategy(risk=None, sizing=None, exit_conditions=True):
    document = {'version': '1.2', 'metadata': {'name': 'parity s2'}, 'strategy': {
        'id': 'parity_s2',
        'indicators': [{'id': 'sma', 'alias': 'fast', 'params': {'period': 3}}],
        'entry': {'logic': 'AND', 'conditions': [
            {'indicator': 'close', 'operator': 'cross_above', 'compare_to': 'fast'}]}}}
    if exit_conditions:
        document['strategy']['exit'] = {'logic': 'AND', 'conditions': [
            {'indicator': 'close', 'operator': 'less_than', 'compare_to': 'fast'}]}
    if risk:
        document['risk'] = risk
    if sizing:
        document['strategy']['position_sizing'] = sizing
    return StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})


def generator(symbols=('005930',), market='krx', capital=1000.0, **kwargs):
    config = CodeGenConfig(market=market, interval='1d', commission_rate=0.001, slippage=0.001,
                           krx_instruments={s: KRX for s in symbols} if market == 'krx' else None,
                           currency='KRW' if market == 'krx' else 'USD', initial_capital=capital)
    gen = LeanCodeGenerator(strategy(**kwargs), config)
    return gen, gen.generate(list(symbols), '2026-01-02', '2026-03-31', capital)


def algorithm_method(code, name):
    algorithm = next(n for n in ast.parse(code).body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    return next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == name)


def test_readiness_is_a_flag_so_prev_values_and_history_never_skip_a_bar():
    _, code = generator()
    on_data = ast.unparse(algorithm_method(code, 'OnData'))
    assert 'indicators_ready = all(' in on_data and 'series_ready = True' in on_data
    assert 'if priority_exit_reason is None and (not in_warmup) and indicators_ready and series_ready:' in on_data
    # the only `continue`s left are the missing-subscription and LEAN-warmup guards
    assert on_data.count('continue') == 2


def test_unready_indicator_never_records_a_previous_value_but_price_always_does():
    gen, _ = generator()
    prev = compile(textwrap.dedent(gen._generate_prev_update()), '<prev>', 'exec')
    for ready in (False, True):
        runtime = SimpleNamespace(indicators={'s': {'fast': SimpleNamespace(IsReady=ready)}},
                                  prev_values={'s': {}})
        bar = SimpleNamespace(Open=1., High=2., Low=0.5, Volume=3.)
        exec(prev, {'self': runtime, 'symbol': 's', 'price': 1.5, 'bar': bar, 'fast': 0.0})
        assert runtime.prev_values['s']['price'] == 1.5 and runtime.prev_values['s']['volume'] == 3.
        assert ('fast' in runtime.prev_values['s']) is ready


def test_unready_indicator_value_is_not_pushed_into_offset_history():
    document = {'version': '1.2', 'metadata': {'name': 'offset history'}, 'strategy': {
        'id': 'offset_history',
        'indicators': [{'id': 'sma', 'alias': 'fast', 'params': {'period': 3}}],
        'entry': {'logic': 'AND', 'conditions': [
            {'indicator': 'fast', 'operator': 'greater_than', 'value': 1,
             'candle_reference': 'closed_offset', 'candle_offset_bars': 2}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1d', krx_instruments={'005930': KRX}))
    line = next(row for row in gen._generate_history_appends(None, '').splitlines() if '_push_history' in row)
    pushed = []
    scope = {'self': SimpleNamespace(indicators={'s': {'fast': SimpleNamespace(IsReady=False)}},
                                     _push_history=lambda symbol, name, value: pushed.append(value)),
             'symbol': 's', 'fast': 0.0}
    exec(line.strip(), scope)
    scope['self'].indicators['s']['fast'].IsReady = True
    scope['fast'] = 7.0
    exec(line.strip(), scope)
    assert pushed == [None, 7.0]


def test_set_cash_keeps_fractional_capital_and_integer_notation():
    assert 'self.SetCash("USD", 1234.5678, 1.0)' in generator(market='us', capital=1234.5678)[1]
    assert 'self.SetCash("USD", 100, 1.0)' in generator(market='us', capital=100.0)[1]


def test_multi_symbol_sleeves_follow_fills_even_without_risk_and_size_from_the_sleeve():
    gen, code = generator(symbols=('005930', '000660'), capital=1000.0)
    assert 'self.symbol_cash[symbol] = 1000.0 / 2' in code and 'def OnOrderEvent' in code
    namespace = {'OrderStatus': SimpleNamespace(Filled='F', PartiallyFilled='P')}
    exec(textwrap.dedent(gen._generate_order_event_handler()), namespace)
    runtime = SimpleNamespace(symbol_cash={'A': 500.0, 'B': 500.0})
    event = lambda status, symbol, qty, price, fee: SimpleNamespace(
        Status=status, Symbol=symbol, FillQuantity=qty, FillPrice=price,
        OrderFee=SimpleNamespace(Value=SimpleNamespace(Amount=fee)))
    namespace['OnOrderEvent'](runtime, event('F', 'A', 10, 5.0, 1.0))      # buy 10 @ 5 + fee 1
    assert runtime.symbol_cash == {'A': 449.0, 'B': 500.0}
    namespace['OnOrderEvent'](runtime, event('F', 'A', -10, 6.0, 2.0))     # sell 10 @ 6 - fee 2
    assert runtime.symbol_cash == {'A': 507.0, 'B': 500.0}
    namespace['OnOrderEvent'](runtime, event('S', 'A', 1, 5.0, 0.0))       # unfilled: untouched
    assert runtime.symbol_cash['A'] == 507.0

    methods = [algorithm_method(code, name) for name in ('_entry_quantity', '_predict_fill', '_commission')]
    scope = {'math': math, 'execution_fill_price': execution_fill_price, 'krx_tick_size': krx_tick_size}
    exec(compile(ast.fix_missing_locations(ast.Module(body=[ast.ClassDef(
        name='Sizing', bases=[], keywords=[], decorator_list=[], body=methods)], type_ignores=[])), '<sizing>', 'exec'), scope)
    from datetime import datetime
    stub = scope['Sizing']()
    stub.krx_instruments = {'005930': KRX}
    stub.commission_rates = {'005930': 0.001}
    stub._last_bar_time = datetime(2026, 1, 5)
    symbol = Symbol('005930')
    stub.symbol_cash = {symbol: 500.0}
    class Portfolio:
        Cash = TotalPortfolioValue = 1000.0

        def __getitem__(self, _symbol):
            return SimpleNamespace(Quantity=0)
    stub.Portfolio = Portfolio()
    # `full` sizing buys with the symbol's own 500 sleeve, never the shared 1000 cash.
    assert 1 <= stub._entry_quantity(symbol, 100.0) <= 5
    stub.symbol_cash = {symbol: 99.0}
    assert stub._entry_quantity(symbol, 100.0) == 0


def test_stop_loss_gap_exit_uses_the_open_and_a_dedicated_tag():
    risk = {'stop_loss': {'enabled': True, 'percent': 2.0}}
    gen, code = generator(risk=risk)
    on_data = ast.unparse(algorithm_method(code, 'OnData'))
    assert 'stop_loss_hit = True' in on_data
    assert "0 < float(bar.Open) < self.entry_prices[symbol] * (1 - 2.0 / 100)" in on_data
    assert "self._pending_gap_fill_price[symbol] = float(bar.Open)" in on_data
    assert "tag='STOP_LOSS_GAP'" in on_data and "tag='graph exit matched: Sell'" in on_data
    assert 'SetFillModel(CustomFillModel(self))' in code
    # no stop loss: no fill model, the ordinary exit stays a single close-based liquidation
    plain = generator()[1]
    assert 'CustomFillModel' not in plain
    assert 'STOP_LOSS_GAP' not in ast.unparse(algorithm_method(plain, 'OnData'))


def test_custom_fill_and_fee_models_price_the_gap_at_the_open():
    risk = {'stop_loss': {'enabled': True, 'percent': 2.0}}
    gen, _ = generator(risk=risk)
    base = type('ImmediateFillModel', (), {
        '__init__': lambda self: None,
        'MarketFill': lambda self, asset, order: SimpleNamespace(FillPrice=asset.close)})
    namespace = {'ImmediateFillModel': base, 'execution_fill_price': execution_fill_price}
    exec(gen._generate_fill_model(), namespace)
    symbol = Symbol('005930')
    pending = {symbol: 90.0}
    algorithm = SimpleNamespace(_pending_gap_fill_price=pending, krx_instruments={'005930': KRX})
    asset = SimpleNamespace(close=100.0, GetLastData=lambda: SimpleNamespace(
        Time=SimpleNamespace(strftime=lambda _fmt: '2026-01-05')))
    model = namespace['CustomFillModel'](algorithm)
    gap = SimpleNamespace(Symbol=symbol, Tag='STOP_LOSS_GAP', Direction=1)
    expected = execution_fill_price(90.0, 0.001, False, '2026-01-05', 'KOSPI', 'STOCK', PROFILES['krx'])
    assert model.MarketFill(asset, gap).FillPrice == expected < 90.0
    assert model.MarketFill(asset, SimpleNamespace(Symbol=symbol, Tag='graph exit matched: Sell', Direction=1)).FillPrice == 100.0
    pending.clear()
    assert model.MarketFill(asset, gap).FillPrice == 100.0

    fee_source = gen._generate_fee_model()
    fee_ns = {'math': math, 'krx_tick_size': krx_tick_size, 'FeeModel': object, 'OrderFee': lambda cash: cash,
              'CashAmount': lambda amount, currency: amount, 'OrderDirection': SimpleNamespace(Buy=0, Sell=1)}
    exec(fee_source, fee_ns)
    commissions, schedule = gen._fee_tables()
    shared = {symbol: 90.0}
    def fee(tag):
        model = fee_ns['CustomFeeModel']('KOSPI', 'STOCK', 0.001, [('0000-01-01', '9999-12-31', 0.0, 0.0)], '005930', shared)
        bar = SimpleNamespace(Time=SimpleNamespace(strftime=lambda _fmt: '2026-01-05'))
        order = SimpleNamespace(Direction=1, Quantity=-1000, Symbol=symbol, Tag=tag)
        return model.GetOrderFee(SimpleNamespace(Order=order, Security=SimpleNamespace(Price=100.0, GetLastData=lambda: bar)))
    assert fee('STOP_LOSS_GAP') < fee('graph exit matched: Sell')   # commission on the open, not the close
