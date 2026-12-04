"""session.* aggregates only the selected US session while other bars stay in the line."""
import ast
import math
from datetime import datetime, timedelta
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from test_session_fund_u5 import SPEC


def test_lean_us_session_volume_excludes_premarket_bar():
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(SPEC['strategy']))
    gen = LeanCodeGenerator(schema, CodeGenConfig(market='us', session='regular', interval='5m'))
    tree = ast.parse(gen.generate(['fixture'], '2024-07-01', '2024-07-01'))
    algorithm = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == '_update_session')
    scope = {'ZoneInfo': ZoneInfo, 'timedelta': timedelta}
    exec(compile(ast.Module(body=[method], type_ignores=[]), '<session>', 'exec'), scope)
    stub = SimpleNamespace(prev_values={'s': {}}, session_values={})
    def feed(hour, minute, volume):
        bar = SimpleNamespace(Time=datetime(2024, 7, 1, hour, minute), Open=1.0, High=1.0, Low=1.0, Close=1.0, Volume=volume)
        scope['_update_session'](stub, 's', bar)
        return stub.session_values['s']['volume']
    assert math.isnan(feed(8, 5, 7))      # visible 08:05 = premarket
    assert feed(9, 35, 3) == 3.0          # first regular bar, not 10
    assert feed(16, 0, 2) == 5.0          # visible 16:00 closes the last regular bar
    assert math.isnan(feed(16, 5, 9))     # after-hours
