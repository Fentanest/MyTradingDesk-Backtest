"""Shared LEAN execution model: USD fractional fills and unchanged KRW fee cases."""
import math
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock

import pytest
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.costs import load_cost_table, resolve_costs
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_us_request_support import build_us_daily_request


def us_generator():
    template = Path(__file__).parents[1] / 'templates/sma_crossover.kis.yaml'
    costs = resolve_costs(load_cost_table(), market='us', broker='kiwoom', venue='krx',
        instruments={}, symbols=['AAPL'], start_date='2024-05-01', end_date='2024-05-07',
        commission_rate=None, tax_rate=None, slippage=0.001)
    return LeanCodeGenerator(StrategyFileLoader.load_schema_with_params(template), CodeGenConfig(
        market='us', session='regular', currency=costs.currency, commission_rates=costs.commission_rates,
        us_sell_fees=costs.us_sell_fees, slippage=costs.slippage)), costs


def test_us_fractional_fill_and_regulatory_costs():
    gen, costs = us_generator()
    namespace = dict(math=math, krx_tick_size=krx_tick_size, FeeModel=object,
        OrderFee=lambda cash: cash, CashAmount=lambda amount, currency: (amount,currency),
        OrderDirection=SimpleNamespace(Buy=0, Sell=1))
    exec(gen._generate_fee_model(), namespace)
    model = namespace['CustomFeeModel']('', '', costs.commission_rates['AAPL'], [], 'AAPL')
    for price, buy, quantity, expected_fill in [(102.1234, True, 3, 102.2255), (98.5678, False, 3, 98.4692)]:
        assert model._fill_price(price, buy, '2024-05-03') == expected_fill
        value = round(expected_fill * 10000) * quantity
        fee = math.floor(value * costs.commission_rates['AAPL'])
        if not buy:
            fee += costs.us_sell_fee_units('AAPL', '2024-05-03', value, quantity, 10000)
        parameters = SimpleNamespace(Order=SimpleNamespace(Direction=0 if buy else 1, Quantity=quantity),
            Security=SimpleNamespace(Price=price, GetLastData=lambda:SimpleNamespace(Time=datetime(2024,5,3))))
        assert model.GetOrderFee(parameters) == (fee / 10000, 'USD')
    code = gen.generate(['AAPL'], '2024-05-01', '2024-05-07', 10000)
    assert 'SetAccountCurrency("USD")' in code
    assert 'SymbolProperties(symbol_str, "USD", 1, 0.0001, 1, symbol_str)' in code
    assert 'self._predict_fill(price, symbol)' in code


def test_context_guard_keeps_unverified_axes_closed():
    req = build_us_daily_request()
    validate_lean_market_context(req)
    for session in [None, 'regular', 'premarket', 'after', 'daytime']:
        validate_lean_market_context(req.model_copy(update={'session':session, 'interval':'240m'}))
    for update in [
        {'session':'premarket'}, {'interval':'2m'}, {'market':'kr'}, {'venue':'nxt'},
        {'interval':'60m', 'session':'closed'}, {'interval':'60m', 'session':'all_extended'},
    ]:
        with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED'):
            validate_lean_market_context(req.model_copy(update=update))


def test_equal_rebalance_is_refused_not_silently_ignored():
    req = build_us_daily_request()
    assert req.portfolio_allocation == 'equal_static'
    validate_lean_market_context(req)
    for allocation in ('equal_rebalance', ' equal_rebalance ', 'unknown'):
        with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED'):
            validate_lean_market_context(req.model_copy(update={'portfolio_allocation': allocation, 'rebalance_every_bars': 5}))


def test_dynamic_universe_is_refused_not_silently_ignored():
    req = build_us_daily_request()
    assert req.dynamic_universe is None
    validate_lean_market_context(req)
    dynamic = {'rebalance_schedule': 'monthly', 'top_n': 5, 'market': 'us', 'rank_by': 'adv'}
    with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED.*dynamic_universe'):
        validate_lean_market_context(req.model_copy(update={'dynamic_universe': dynamic}))


@pytest.mark.parametrize('session', [None, 'daytime'])
def test_lean_preflight_accepts_us_direct_minutes_with_existing_order_window(session):
    from lean_backend.strategy_check import check_strategy

    source = (Path(__file__).parents[1] / 'templates/sma_crossover.kis.yaml').read_text()
    request = build_us_daily_request().model_copy(update={'session': session, 'interval': '240m'})
    context = request.model_dump(exclude_none=True)
    body = {'yaml': source, 'validation_mode': 'execution', 'context': context}
    result = check_strategy(body)
    assert result['execution']['status'] == 'supported', result
    if session is None:
        context['interval'] = '1d'
        assert check_strategy(body)['execution']['status'] == 'needs_context'


@pytest.mark.parametrize('venue', [None, 'krx', 'us'])
def test_us_venue_accepts_legacy_request_and_replayed_result(venue):
    payload = build_us_daily_request().model_dump()
    payload.pop('venue')
    if venue is not None:
        payload['venue'] = venue
    request = BacktestRunRequest(**payload)
    assert request.venue == 'us'
    validate_lean_market_context(request)


@pytest.mark.asyncio
async def test_missing_us_costs_refused_before_job_creation(tmp_path):
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    req = build_us_daily_request().model_copy(update={'broker':None})
    with pytest.raises(LeanBacktestError, match='COST_DEFAULT_UNAVAILABLE'):
        await service.submit(req)
    service.jobs.create.assert_not_awaited()


def test_search_inputs_are_refused_by_lean_not_silently_ignored():
    req = build_us_daily_request()
    for update in (
        {'parameter_grid': {'fast_period': [3, 5]}},
        {'walk_forward': {'mode': 'rolling', 'folds': 3}},
        {'optimization_objective': 'sortino'},
    ):
        with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED'):
            validate_lean_market_context(req.model_copy(update=update))
    validate_lean_market_context(req.model_copy(update={'parameter_grid': {}}))
