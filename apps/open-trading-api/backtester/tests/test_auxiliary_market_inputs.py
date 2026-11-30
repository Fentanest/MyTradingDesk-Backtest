"""The generator and auxiliary reader share equity target format inputs."""
import copy
import json
from datetime import date, datetime
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.models.market_data import Bar
from lean_backend.auxiliary import prepare
from lean_service_service_builder_support import build_test_service


@pytest.mark.asyncio
@pytest.mark.parametrize('market,symbol,target,visible', [
    ('krx', '005930', '000660', '20240504 01:00:00'),
    ('us', 'AAPL', 'QQQ', '20240503 16:00:00'),
])
async def test_auxiliary_equity_uses_strategy_market_and_closed_bar_clock(tmp_path, market, symbol, target, visible):
    fixture = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures/F13-series.json'
    document = copy.deepcopy(json.loads(fixture.read_text())['strategy'])
    for stage in ('entry', 'exit'):
        document['strategy'][stage]['conditions'][0].update(series_target=target, series_timeframe='1d')
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document))
    generator = LeanCodeGenerator(schema, CodeGenConfig(market=market, interval='15m'))
    key = generator._series_key(target, '1d')
    assert f'/Data/auxiliary/{key}/' in generator.generate([symbol], '2024-05-03', '2024-05-03')
    row = Bar(time=datetime(2024, 5, 3), open=10, high=12, low=9, close=11, volume=100)
    store = SimpleNamespace(fetch_equity=AsyncMock(return_value=[row]), fetch_index=AsyncMock())
    workspace = SimpleNamespace(data_dir=tmp_path)
    start = date(2024, 5, 3)
    end = date(2024, 5, 4) if market == 'krx' else start
    await prepare(store, workspace, [symbol], [(target, '1d')], '15m', start, end, equity_market=market)
    store.fetch_equity.assert_awaited_once_with(
        market=market, symbol=target, timeframe='1d', start_date=start, end_date=end, execution=True)
    store.fetch_index.assert_not_awaited()
    path = tmp_path / 'auxiliary' / generator._series_key(target, '1d') / f'{symbol.lower()}.csv'
    stamp, *values = path.read_text().strip().split(',')
    assert stamp == visible
    assert list(map(float, values)) == [10, 12, 9, 11, 100]

    # Execution proof/finality errors remain authoritative at the reader boundary.
    store.fetch_equity.side_effect = ValueError('SERIES_INPUT_UNAVAILABLE: proof missing')
    with pytest.raises(ValueError, match='proof missing'):
        await prepare(store, workspace, [symbol], [(target, '1d')], '15m', start, end, equity_market=market)


@pytest.mark.asyncio
@pytest.mark.parametrize('market,target', [('krx', 'QQQ'), ('us', '005930'), ('us', '../QQQ')])
async def test_auxiliary_rejects_other_market_or_unsafe_targets_before_read(tmp_path, market, target):
    store = SimpleNamespace(fetch_equity=AsyncMock(), fetch_index=AsyncMock())
    with pytest.raises(ValueError, match='SERIES_TARGET_UNSUPPORTED'):
        await prepare(store, SimpleNamespace(data_dir=tmp_path), ['AAPL'], [(target, '1d')],
                      '1d', date(2024, 5, 3), date(2024, 5, 3), equity_market=market)
    store.fetch_equity.assert_not_awaited()


@pytest.mark.asyncio
@pytest.mark.parametrize('market,symbol,target', [('krx', '005930', '000660'), ('us', 'AAPL', 'QQQ')])
async def test_daily_service_prepares_referenced_equity_csv(tmp_path, market, symbol, target):
    row = Bar(time=datetime(2024, 5, 3), open=10, high=12, low=9, close=11, volume=100)
    store = SimpleNamespace(fetch_equity=AsyncMock(return_value=[row]), fetch_index=AsyncMock())
    service = build_test_service(tmp_path, gateway=object(), candle_store=store)
    workspace = SimpleNamespace(data_dir=tmp_path / 'data')
    kwargs = dict(workspace=workspace, symbols=[symbol], start_date=date(2024, 5, 3),
                  end_date=date(2024, 5, 3), interval='1d', mode='prod', series_refs=[(target, '1d')])
    if market == 'us':
        await service._prepare_us_data(**kwargs)
    else:
        await service._prepare_krx_data(job_id='fixture', **kwargs)
    assert [(c.kwargs['market'], c.kwargs['symbol'], c.kwargs['execution'])
            for c in store.fetch_equity.await_args_list] == [(market, symbol, True), (market, target, True)]
    path = workspace.data_dir / 'auxiliary' / LeanCodeGenerator._series_key(target, '1d') / f'{symbol.lower()}.csv'
    stamp, *values = path.read_text().strip().split(',')
    assert stamp == ('20240503 16:00:00' if market == 'krx' else '20240503 20:00:00')
    assert list(map(float, values)) == [10, 12, 9, 11, 100]

