"""session.* aggregates only the selected US session while other bars stay in the line."""
import ast
import json
import math
from datetime import datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import yaml
import pytest
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.models.market_data import Bar
from lean_backend.equity_data import project_minutes
from test_session_fund_u5 import SPEC


def session_updater(minutes):
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(SPEC['strategy']))
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='us', session='regular', interval=f'{minutes}m'))
    tree = ast.parse(gen.generate(['fixture'], '2024-07-01', '2024-07-01'))
    algorithm = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == '_update_session')
    scope = {'ZoneInfo': ZoneInfo, 'timedelta': timedelta}
    exec(compile(ast.Module(body=[method], type_ignores=[]), '<session>', 'exec'), scope)
    stub = SimpleNamespace(prev_values={'s': {}}, session_values={})
    def update(bar):
        scope['_update_session'](stub, 's', bar)
        return stub.session_values['s']['volume']
    return update


def test_lean_us_session_volume_excludes_premarket_bar():
    update = session_updater(5)
    def feed(hour, minute, volume):
        bar = SimpleNamespace(Time=datetime(2024, 7, 1, hour, minute), Open=1.0, High=1.0, Low=1.0, Close=1.0, Volume=volume)
        return update(bar)
    assert math.isnan(feed(8, 5, 7))      # visible 08:05 = premarket
    assert feed(9, 35, 3) == 3.0          # first regular bar, not 10
    assert feed(16, 0, 2) == 5.0          # visible 16:00 closes the last regular bar
    assert math.isnan(feed(16, 5, 9))     # after-hours


def test_lean_us_session_volume_matches_shared_crossing_bars():
    fixture = Path(__file__).parents[2] / 'contracts/us-minute-chronological-parity-v1.json'
    for case in json.loads(fixture.read_text())['equity_cases']:
        rows = [row for row in case['rows'] if 'regular_session_volume' in row]
        if not rows:
            continue
        minutes = case['minutes']
        update = session_updater(minutes)
        bars = []
        for row in rows:
            o, h, l, c, v = row['ohlcv']
            start = datetime.fromisoformat(row['start_et']).replace(tzinfo=None)
            bars.append(Bar(time=start, open=o, high=h, low=l, close=c, volume=v))
        for index, row in enumerate(rows):
            visible = datetime.fromisoformat(row['visible_et'])
            before = visible - timedelta(seconds=1)
            if index == 0:
                with pytest.raises(ValueError, match='no closed minute bars'):
                    project_minutes(bars, minutes, 'us', native=True, as_of=before)
            else:
                assert len(project_minutes(bars, minutes, 'us', native=True, as_of=before)) == index
            closed = project_minutes(bars, minutes, 'us', native=True, as_of=visible)
            assert len(closed) == index + 1
            bar = closed[-1]
            assert bar.time == visible.replace(tzinfo=None)
            actual = update(SimpleNamespace(Time=bar.time, Open=bar.open, High=bar.high,
                                            Low=bar.low, Close=bar.close, Volume=bar.volume))
            expected = row['regular_session_volume']
            assert (math.isnan(actual) if expected is None else actual == expected), (row['start_et'], actual)
