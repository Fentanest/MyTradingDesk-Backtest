"""D528: the shared sibling contract decides which US minute bars the LEAN input line keeps."""
import ast
import hashlib
import json
import math
import struct
import textwrap
from datetime import UTC, datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.models.market_data import Bar
from lean_backend.equity_data import project_minutes, us_session_at
from test_session_fund_u5 import SPEC

CONTRACTS = Path(__file__).parents[2] / 'contracts'
SIBLING = json.loads((CONTRACTS / 'us-minute-daytime-inclusion-contract.json').read_text())
V1 = json.loads((CONTRACTS / 'us-minute-chronological-parity-v1.json').read_text())
FAR = datetime(2030, 1, 1, tzinfo=UTC)
ET = ZoneInfo('America/New_York')


def wall(value):
    return datetime.fromisoformat(value).replace(tzinfo=None)


def kept(rows, minutes, window):
    """Start labels kept by the projection (provider start labels, as the store returns them)."""
    bars = [Bar(time=wall(row['start_et']), open=o, high=h, low=l, close=c, volume=v)
            for row in rows for o, h, l, c, v in [row['ohlcv']]]
    try:
        out = project_minutes(bars, minutes, 'us', native=True, as_of=FAR, order_window=window)
    except ValueError as error:
        assert 'no closed minute bars' in str(error)
        return []
    return [bar.time - timedelta(minutes=minutes) for bar in out]


def test_sibling_contract_supersedes_only_daytime_of_v1():
    assert SIBLING['supersedes'] == {'file': 'us-minute-chronological-parity-v1.json',
                                     'order_windows': ['daytime'], 'decision': 'D528'}
    assert 'daytime' in V1['order_windows'] and len(SIBLING['cases']) == 23
    assert SIBLING['strategy_input_modes']['daytime']['input_mode'] == 'chronological_with_daytime'


@pytest.mark.parametrize('case', SIBLING['cases'], ids=lambda case: case['id'])
def test_lean_minute_input_matches_d528_cases(case):
    start = wall(case['start_et'])
    code, trading_date = us_session_at(start)
    assert code == case['expected_session_code']
    if code != 'closed':  # the contract's trading_date of a closed row is informational only
        assert trading_date.isoformat() == case['expected_trading_date']
    row = dict(start_et=case['start_et'], ohlcv=[1.0, 2.0, 0.5, 1.5, 3.0])
    assert (kept([row], case['minutes'], 'daytime') == [start]) is case['include_when_daytime']
    for window in (None, 'premarket', 'regular', 'after'):
        assert (kept([row], case['minutes'], window) == [start]) is case['include_when_non_daytime']


def test_daytime_midnight_wrap_rows_hash_in_both_modes():
    case = SIBLING['daytime_midnight_wrap_parity']
    minutes, as_of = case['minutes'], datetime.fromisoformat(case['as_of_et'])
    bars = [Bar(time=wall(row['start_et']), open=row['ohlcv'][0], high=row['ohlcv'][1], low=row['ohlcv'][2],
                close=row['ohlcv'][3], volume=row['ohlcv'][4]) for row in case['rows']]
    for window, key, flag in ((None, 'expected_sha256_non_daytime', 'include_when_non_daytime'),
                              ('daytime', 'expected_sha256_daytime', 'include_when_daytime')):
        out = project_minutes(bars, minutes, 'us', native=True, as_of=as_of, order_window=window)
        expected_rows = [row for row in case['rows'] if row[flag]]
        assert len(out) == len(expected_rows)
        payload = bytearray()
        for bar, row in zip(out, expected_rows):
            visible = int(bar.time.replace(tzinfo=ET).timestamp())
            assert visible == int(datetime.fromisoformat(row['visible_et']).timestamp())
            payload += struct.pack('<qq5d', visible - minutes * 60, visible,
                                   bar.open, bar.high, bar.low, bar.close, bar.volume)
        assert hashlib.sha256(payload).hexdigest() == case[key], window


def session_updater(session, minutes):
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(SPEC['strategy']))
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='us', session=session, interval=f'{minutes}m'))
    tree = ast.parse(gen.generate(['fixture'], '2026-08-10', '2026-08-11'))
    algorithm = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == '_update_session')
    scope = {'ZoneInfo': ZoneInfo, 'timedelta': timedelta}
    exec(compile(ast.Module(body=[method], type_ignores=[]), '<session>', 'exec'), scope)
    stub = SimpleNamespace(prev_values={'s': {}}, session_values={})

    def update(bar):
        scope['_update_session'](stub, 's', bar)
        return stub.session_values['s']['volume']
    return update


def test_daytime_session_volume_runs_across_et_midnight():
    case = SIBLING['daytime_midnight_wrap_parity']
    update = session_updater('daytime', case['minutes'])
    bars = [Bar(time=wall(row['start_et']), open=row['ohlcv'][0], high=row['ohlcv'][1], low=row['ohlcv'][2],
                close=row['ohlcv'][3], volume=row['ohlcv'][4]) for row in case['rows']]
    closed = project_minutes(bars, case['minutes'], 'us', native=True,
                             as_of=datetime.fromisoformat(case['as_of_et']), order_window='daytime')
    assert len(closed) == len(case['rows'])
    for bar, row in zip(closed, case['rows']):
        actual = update(SimpleNamespace(Time=bar.time, Open=bar.open, High=bar.high, Low=bar.low,
                                        Close=bar.close, Volume=bar.volume))
        expected = row['daytime_session_volume']
        assert (math.isnan(actual) if expected is None else actual == expected), row['start_et']


def entry_window_runner(session, minutes):
    """Execute the generated order-window lines: `inside` follows the bar START (visible - interval)."""
    document = {'version': '1.2', 'metadata': {'name': 'window gate'}, 'strategy': {'id': 'window_gate',
                'indicators': [], 'entry': {'logic': 'AND', 'conditions': [
                    {'indicator': 'close', 'operator': 'greater_than', 'value': 0}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='us', session=session, interval=f'{minutes}m'))
    lines = gen.generate(['AAPL'], '2026-08-10', '2026-08-11').splitlines()
    first = next(i for i, line in enumerate(lines) if line.strip() == 'stamp = bar.Time')
    last = next(i for i, line in enumerate(lines) if line.strip() == 'entry_signal = entry_signal and inside')
    module = compile(textwrap.dedent('\n'.join(lines[first:last + 1])), '<window gate>', 'exec')

    def inside(visible):
        scope = {'bar': SimpleNamespace(Time=visible), 'ZoneInfo': ZoneInfo, 'timedelta': timedelta, 'entry_signal': True}
        exec(module, scope)
        return scope['entry_signal']
    return inside


def test_generated_order_window_gate_uses_bar_start_not_visible_time():
    inside = entry_window_runner('daytime', 5)
    # LEAN bar.Time is the visible (end) time: 20:05 is the first daytime bar (starts 20:00),
    # 04:00 is the last daytime bar (starts 03:55) and 04:05 already belongs to premarket.
    assert inside(datetime(2026, 8, 10, 20, 0)) is False       # starts 19:55 = after
    assert inside(datetime(2026, 8, 10, 20, 5)) is True
    assert inside(datetime(2026, 8, 11, 0, 0)) is True         # bar 23:55 crosses ET midnight
    assert inside(datetime(2026, 8, 11, 0, 5)) is True         # first bar after midnight
    assert inside(datetime(2026, 8, 11, 4, 0)) is True
    assert inside(datetime(2026, 8, 11, 4, 5)) is False
    regular = entry_window_runner('regular', 5)
    assert regular(datetime(2026, 8, 11, 9, 30)) is False      # starts 09:25 = premarket
    assert regular(datetime(2026, 8, 11, 9, 35)) is True
    assert regular(datetime(2026, 8, 11, 16, 0)) is True
    assert regular(datetime(2026, 8, 11, 16, 5)) is False


def test_generator_adds_no_window_gate_without_a_us_minute_window():
    document = {'version': '1.2', 'metadata': {'name': 'no gate'}, 'strategy': {'id': 'no_gate',
                'indicators': [], 'entry': {'logic': 'AND', 'conditions': [
                    {'indicator': 'close', 'operator': 'greater_than', 'value': 0}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    for config in (CodeGenConfig(market='us', interval='5m'),
                   CodeGenConfig(market='us', session='daytime', interval='1d'),
                   CodeGenConfig(market='krx', session='daytime', interval='5m')):
        assert 'entry_signal and inside' not in LeanCodeGenerator(schema, config).generate(
            ['AAPL'], '2026-08-10', '2026-08-11')
