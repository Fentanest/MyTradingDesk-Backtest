"""U3 minimum shared cases: pre-job guard, F08 generated-code and signal trace."""
import asyncio
import json
import math
import os
import textwrap
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.http_errors import user_error
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import (
    LeanBacktestError,
    collect_lean_unsupported_strategy_features,
)
from lean_service_backtest_harness_support import build_backtest_service

FIXTURES = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'
SPEC = json.loads((FIXTURES / 'U3-acceptance.json').read_text())


def source_for(case):
    raw = yaml.safe_load((FIXTURES / case.get('file', 'F08-legacy-stage.kis.yaml')).read_text())
    raw['strategy'].update(case.get('strategy', {}))
    return yaml.safe_dump(raw)


@pytest.mark.asyncio
@pytest.mark.parametrize('venue,session', [('nxt', 'NX'), ('unified', 'UN')])
async def test_u3_explicit_lean_rejects_unsupported_market_context(venue, session, tmp_path):
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    service._run_job = AsyncMock()
    service._prepare_workspace = Mock(side_effect=AssertionError('must not prepare workspace'))
    request = BacktestRunRequest.model_validate({
        'engine': 'lean', 'market': 'kr', 'venue': venue, 'session': session,
        'symbols': ['005930'], 'start_date': '2024-05-01', 'end_date': '2024-05-03',
        'yaml_content': (FIXTURES / 'F08-legacy-stage.kis.yaml').read_text(),
    })
    with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED') as error:
        await service.submit(request)
    assert '실행 방식에서 캔들 재생을 선택' in str(error.value)
    assert f'venue={venue}' in str(error.value)
    assert f'session={session}' in str(error.value)
    service.jobs.create.assert_not_called()
    service._run_job.assert_not_called()
    service._prepare_workspace.assert_not_called()


@pytest.mark.asyncio
@pytest.mark.parametrize('case', SPEC['cases'], ids=lambda c: c['id'])
async def test_u3_pre_job_acceptance(case, tmp_path):
    source = source_for(case)
    reasons = collect_lean_unsupported_strategy_features(source)
    assert set(r.split(':')[0] for r in reasons) == set(case['lean_codes'])
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    service._prepare_workspace = Mock(side_effect=AssertionError('must not prepare workspace'))
    service._run_job = AsyncMock()
    # Exercise saved ID resolution too; the worker receives the checked bytes.
    service.gateway.fetch_strategy_yaml = AsyncMock(return_value=source)
    request = BacktestRunRequest(strategy_id='f08', symbols=['005930'], start_date='2024-05-01', end_date='2024-05-03', broker='kiwoom')
    if reasons:
        with pytest.raises(LeanBacktestError) as error:
            await service.submit(request)
        for code in case['lean_codes']:
            assert code in str(error.value)
        # 사용자 안내는 표 문구: 캔들 재생이 받아 주는 전략에만 「캔들 재생 선택」을 권한다.
        code, message = user_error(str(error.value), error.value.path)
        assert code in case['lean_codes']
        assert ('실행 방식에서 캔들 재생을 선택' in message) == case.get('rust_accepts', False)
        service.jobs.create.assert_not_called()
        service._run_job.assert_not_called()
    else:
        await service.submit(request)
        await asyncio.sleep(0)
        service.jobs.create.assert_awaited_once()
        service._run_job.assert_awaited_once()
        assert service._run_job.call_args.args[1].yaml_content == source
    service._prepare_workspace.assert_not_called()


def test_u3_f08_generated_trace(monkeypatch):
    clock = Mock(wraps=datetime)
    clock.now.return_value = datetime(2024, 5, 1)
    monkeypatch.setattr('kis_backtest.codegen.generator.datetime', clock)
    traces, codes, schemas = [], [], []
    for case in SPEC['cases'][:2]:
        schema = StrategyFileLoader.load_schema_from_string(source_for(case))
        gen = LeanCodeGenerator(schema, CodeGenConfig())
        schemas.append(schema.model_dump(mode='json'))
        codes.append(gen.generate(['005930'], '2024-05-01', '2024-06-30'))
        trace, previous = [], {}
        stub = SimpleNamespace(prev_values={'s': previous}, indicators={'s': {}})
        for bar, close in enumerate(SPEC['trace']['close']):
            average = sum(SPEC['trace']['close'][bar-19:bar+1])/20 if bar >= 19 else math.nan
            values = {'self':stub, 'symbol':'s', 'math':math, 'price':close, 'average':average,
                      'bar':SimpleNamespace(Close=close, Open=close, High=close, Low=close, Volume=100)}
            signals = []
            for cond in [schema.entry, schema.exit]:
                exec(textwrap.dedent(gen._generate_single_condition(cond,'signal')),values)
                signals.append(values['signal_signal'])
            trace.append(signals)
            exec(textwrap.dedent(gen._generate_prev_update()), values)
        assert trace == SPEC['trace']['expected_signals']
        traces.append(trace)
    assert schemas[0] == schemas[1]  # Includes entry/exit, risk and sizing projection.
    assert codes[0] == codes[1]  # Whole generated algorithm, including risk handling.
    assert traces[0] == traces[1]
    if directory := os.environ.get('P6_U3_TRACE_DIR'):
        Path(directory, 'lean-f08-trace.json').write_text(json.dumps({'before':traces[0],'after':traces[1],'risk':schemas[0]['risk']},indent=2))
