"""U4 shared fixtures: real YAML adapters/preflight, no engine or data service calls."""
import asyncio
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock

import pytest
import yaml
from kis_backtest.codegen.generator import (
    CodeGenConfig,
    LeanCodeGenerator,
    validate_daily_moving_average_periods,
)
from kis_backtest.core.param_resolver import resolve_document
from kis_backtest.file.loader import StrategyFileLoader
from kis_mcp.parameter_grid import build_parameter_combinations
from lean_backend.preroll import strategy_requirements
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestService

FIXTURES = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'


@pytest.mark.parametrize('name', ['F03-param-resolution', 'F06-daily-ma-limit.backtest'])
@pytest.mark.parametrize('mode', ['raw', 'saved', 'grid'])
def test_param_request_preflight(name, mode):
    source = (FIXTURES / f'{name}.kis.yaml').read_text()
    document = yaml.safe_load(source)
    overrides = document['metadata']['u4']['overrides']
    if mode == 'grid':
        # MCP optimization expands values and submits each as param_overrides.
        candidate = build_parameter_combinations([{'name': 'p', 'min': overrides['p'], 'max': overrides['p'], 'step': 1}])[0]
        overrides = {**overrides, **candidate}
    request = BacktestRunRequest(strategy_id=document['strategy']['id'] if mode != 'raw' else '',
                                 yaml_content=source if mode == 'raw' else '',
                                 symbols=['005930'], start_date='2026-01-01', end_date='2026-02-01',
                                 param_overrides=overrides)
    gateway = SimpleNamespace(fetch_strategy_yaml=AsyncMock(return_value=source))
    resolved_yaml = asyncio.run(LeanBacktestService._resolve_yaml(SimpleNamespace(gateway=gateway), request))
    assert gateway.fetch_strategy_yaml.await_count == (0 if mode == 'raw' else 1)
    schema = StrategyFileLoader.load_schema_with_params(resolved_yaml, request.param_overrides)
    validate_daily_moving_average_periods(schema, request.interval)
    for key, expected in overrides.items():
        assert schema.effective_params[key] == expected and type(schema.effective_params[key]) is type(expected)
    assert schema.indicators[0].params['period'] == overrides['p']
    frame = '15m' if name.startswith('F03') else '1d'
    plan = strategy_requirements(resolved_yaml, request.param_overrides, frame, 'kr')
    assert plan['series'] == [{'target': 'self', 'timeframe': frame,
                               'required_bars': overrides['p']}]
    if name.startswith('F03'):
        closed_offset = resolved_yaml.replace('candle_reference: last_closed', 'candle_reference: closed_offset')
        offset_plan = strategy_requirements(closed_offset, request.param_overrides, frame, 'kr')
        assert offset_plan['series'] == [{'target': 'self', 'timeframe': frame, 'required_bars': overrides['p'] + 1}]
        assert schema.indicators[0].id == 'ema'  # outside options: existing Rust behavior
        assert schema.indicators[0].params['nested'] == [42, {'enabled': False}]
        assert schema.entry.value == 42
        assert schema.entry.series_timeframe == '15m'
        assert schema.entry.candle_offset_bars == 1
    generator = LeanCodeGenerator(schema, CodeGenConfig(interval='15m' if name.startswith('F03') else '1d'))
    generated = generator.generate(['005930'], '2026-01-01', '2026-02-01')
    expected_init = 'ExponentialMovingAverage(21)' if name.startswith('F03') else 'SimpleMovingAverage(240)'
    assert f"self.indicators[symbol]['ma'] = {expected_init}" in generated
    document['strategy']['indicators'][0]['params']['period'] = '$missing'
    with pytest.raises(ValueError, match='PARAM_UNDEFINED'):
        StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), overrides)
    with pytest.raises(ValueError, match='PARAM_TYPE_MISMATCH'):
        StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': '241'})
    if name.startswith('F06'):
        for period in (241, 265):
            high = StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': period})
            for timeframe in ('1d', '15m', '1w', '1mo'):
                validate_daily_moving_average_periods(high, timeframe)
            aux = StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': period, 'tf': '1d'})
            validate_daily_moving_average_periods(aux, '15m')
        generated_265 = LeanCodeGenerator(
            StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': 265}),
            CodeGenConfig(interval='1d')).generate(['005930'], '2026-01-01', '2026-02-01')
        assert "self.indicators[symbol]['ma'] = SimpleMovingAverage(265)" in generated_265
        for bad in (0, -5, 1.5):
            invalid = StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': bad})
            with pytest.raises(ValueError, match='period'):
                validate_daily_moving_average_periods(invalid, '1d')
            aux_bad = StrategyFileLoader.load_schema_with_params(resolved_yaml, {**overrides, 'p': bad, 'tf': '1d'})
            with pytest.raises(ValueError, match='period'):
                validate_daily_moving_average_periods(aux_bad, '15m')


def test_param_nested_state_and_location_contract():
    doc = yaml.safe_load((FIXTURES / 'F03-param-resolution.kis.yaml').read_text())
    doc['strategy']['state'] = {'variables': [{'name': 'memo', 'initial_value': {'values': ['$p', '$enabled']}}]}
    doc['strategy']['graph'] = {'nodes': [{'id': 'write', 'kind': 'state', 'data': {'state_action': 'write', 'variable': 'memo', 'write_expression': '$p'}}]}
    resolved, params = resolve_document(doc)
    assert params['enabled'] is True
    assert resolved['strategy']['graph']['nodes'][0]['data']['write_expression'] == '10'
    assert resolved['strategy']['state']['variables'][0]['initial_value'] == {'values': [10, True]}
    assert resolved['metadata']['description'] == '$p is display text, not interpolation'
    doc['strategy']['entry']['conditions'][0]['output'] = '$p'
    with pytest.raises(ValueError, match='PARAM_REFERENCE_INVALID'):
        StrategyFileLoader.load_schema_with_params(yaml.safe_dump(doc))
