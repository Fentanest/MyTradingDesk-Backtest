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
        assert resolve_document(document, overrides)[0]['strategy']['state']['variables'][0]['initial_value'] == [42, {'enabled': False}]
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


def _ma_schema(period, timeframe='1d', target=None):
    document = yaml.safe_load((FIXTURES / 'F06-daily-ma-limit.backtest.kis.yaml').read_text())
    document['strategy']['params']['tf']['default'] = timeframe
    return StrategyFileLoader.load_schema_with_params(
        yaml.safe_dump(document), {'p': period, 'tf': timeframe})


def test_daily_ma_period_is_judged_against_available_bars():
    validate_daily_moving_average_periods(_ma_schema(12), '1d', available_bars={('self', '1d'): 12})
    with pytest.raises(ValueError, match=r'DAILY_MA_PERIOD_EXCEEDED.*봉 부족\(확보 12봉\)'):
        validate_daily_moving_average_periods(_ma_schema(13), '1d', available_bars={('self', '1d'): 12})
    with pytest.raises(ValueError, match='확보 봉 수 미확인'):
        validate_daily_moving_average_periods(_ma_schema(12), '1d', available_bars={('self', '15m'): 99})
    # 보조 일봉(15분 기준)도 같은 규칙이고, 일봉이 아닌 지표는 대상이 아니다.
    validate_daily_moving_average_periods(_ma_schema(12, '1d'), '15m', available_bars={('self', '1d'): 12})
    validate_daily_moving_average_periods(_ma_schema(500, '15m'), '15m', available_bars={})


@pytest.mark.asyncio
@pytest.mark.parametrize('period,rejected', [(12, False), (13, True)])
async def test_lean_service_rejects_daily_ma_longer_than_secured_bars(tmp_path, monkeypatch, period, rejected):
    from lean_backend.preroll import current as preroll
    from lean_backend.service import LeanBacktestError
    from lean_service_backtest_harness_support import build_backtest_service
    service = build_backtest_service(tmp_path)

    async def prepared(**kwargs):
        # 실제 데이터 준비가 `Preparation.select` 로 기록하는 것과 같은 방식으로 12봉 확보.
        preroll.get().record_available('005930', 'self', '1d', 12)
        return []
    async def signal_ok(self, store):
        return None
    from lean_backend.provider_gaps import GapInput
    monkeypatch.setattr(GapInput, 'require_signal', signal_ok)
    reached = []
    monkeypatch.setattr(service, '_prepare_krx_data', prepared)
    monkeypatch.setattr(service, '_materialize_project',
                        lambda *args: reached.append(True) or (_ for _ in ()).throw(RuntimeError('past-codegen')))
    request = BacktestRunRequest(
        yaml_content=(FIXTURES / 'F06-daily-ma-limit.backtest.kis.yaml').read_text(),
        symbols=['005930'], start_date='2026-01-02', end_date='2026-02-02', interval='1d',
        param_overrides={'p': period}, mode='vps', broker='kiwoom')
    if rejected:
        with pytest.raises(LeanBacktestError, match=r'DAILY_MA_PERIOD_EXCEEDED.*봉 부족\(확보 12봉\)'):
            await service._perform_backtest('job-daily-ma', request)
        assert not reached
    else:
        with pytest.raises(RuntimeError, match='past-codegen'):
            await service._perform_backtest('job-daily-ma', request)


def test_zero_bar_record_matches_self_and_auxiliary_symbol_lookup():
    from lean_backend.preroll import Preparation
    from datetime import UTC, date, datetime
    prep = Preparation({'series': [], 'benchmarks': []}, date(2026, 1, 2), date(2026, 2, 2),
                       'krx', '1d', 'regular', datetime.now(UTC))
    prep.record_available('005930', 'self', '1d', 0)
    assert prep.available_bars_for_symbol('005930') == {('self', '1d'): 0}
    prep.record_available('000660', '000660', '1d', 0)
    assert prep.available_bars_for_symbol('005930') == {('self', '1d'): 0, ('000660', '1d'): 0}
