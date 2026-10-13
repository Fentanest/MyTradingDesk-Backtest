"""F11: same completed candles, values and signals as Rust; no LEAN/Docker I/O."""
import ast
import json
import math
import os
import textwrap
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock
from zoneinfo import ZoneInfo

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestError
from lean_service_backtest_harness_support import build_backtest_service

SPEC = json.loads((Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures/F11-session-fund.json').read_text())


def test_u5_f11_generated_values_and_signals():
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(SPEC['strategy']))
    traces = []
    for case in SPEC['cases']:
        gen = LeanCodeGenerator(schema, CodeGenConfig(market=case['market'], session=case['session'], interval='1m'))
        source = gen.generate(['fixture'], '2026-07-01', '2026-07-03')
        tree = ast.parse(source)
        algorithm = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
        method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == '_update_session')
        scope = {'ZoneInfo': ZoneInfo, 'timedelta': timedelta}
        exec(compile(ast.Module(body=[method], type_ignores=[]), '<generated session>', 'exec'), scope)
        stub = SimpleNamespace(prev_values={'s': {}}, session_values={})
        trace = []
        for row, expected, signals in zip(case['bars'], case['expected_values'], case['expected_signals']):
            # Exercise the same market-local naive Time emitted by CSV Reader.
            stamp = datetime.fromtimestamp(row['ts'], UTC).astimezone(ZoneInfo(case['timezone'])).replace(tzinfo=None)
            bar = SimpleNamespace(Time=stamp, **dict(zip(['Open', 'High', 'Low', 'Close', 'Volume'], row['ohlcv'])))
            scope['_update_session'](stub, 's', bar)
            values = [stub.session_values['s'][field] for field in SPEC['fields']]
            for actual, wanted in zip(values, expected):
                assert abs(actual - wanted) <= 1e-9 + 1e-9 * max(abs(actual), abs(wanted))
            local = {'self': stub, 'symbol': 's', 'bar': bar, 'price': bar.Close, 'math': math}
            actual_signals = []
            for condition in [schema.entry, schema.exit]:
                exec(textwrap.dedent(gen._generate_single_condition(condition, 'signal')), local)
                actual_signals.append(local['signal_signal'])
            assert actual_signals == signals
            trace.append({'values': values, 'signals': actual_signals})
            exec(textwrap.dedent(gen._generate_prev_update()), local)
        traces.append({'id': case['id'], 'trace': trace})
    if directory := os.environ.get('P6_U5_TRACE_DIR'):
        Path(directory, 'lean-f11.json').write_text(json.dumps(traces, indent=2))


@pytest.mark.asyncio
async def test_u5_fund_rejected_before_job_and_codegen(tmp_path):
    doc = json.loads(json.dumps(SPEC['strategy']))
    doc['strategy']['entry']['conditions'][0]['indicator'] = 'fund.roe'
    source = yaml.safe_dump(doc)
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    service.gateway.fetch_strategy_yaml = AsyncMock(return_value=source)
    service._prepare_workspace = Mock(side_effect=AssertionError('must not prepare workspace'))
    service._run_job = AsyncMock()
    request = BacktestRunRequest(strategy_id='f11', symbols=['005930'], start_date='2026-07-01', end_date='2026-07-03')
    with pytest.raises(LeanBacktestError, match=SPEC['fund']['expected_error']):
        await service.submit(request)
    service.jobs.create.assert_not_called()
    service._run_job.assert_not_called()
    service._prepare_workspace.assert_not_called()
    schema = StrategyFileLoader.load_schema_from_string(source)
    with pytest.raises(ValueError, match=SPEC['fund']['expected_error']):
        LeanCodeGenerator(schema)
