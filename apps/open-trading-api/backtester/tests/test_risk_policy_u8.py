"""F12 executes generated sizing/risk/window expressions; no LEAN or data I/O."""
import ast
import json
import math
import os
import re
import textwrap
from datetime import UTC, datetime, timezone
from pathlib import Path
from unittest.mock import AsyncMock
from zoneinfo import ZoneInfo

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.core.risk_policy import apply_request, resolve_policy
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestError
from lean_service_backtest_harness_support import build_backtest_service

SPEC = json.loads((Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures/F12-risk-policy.backtest.json').read_text())


def document(case):
    doc = json.loads(json.dumps(SPEC['base_document']))
    doc['risk'] = case['risk']
    if 'sizing' in case:
        doc['strategy']['position_sizing'] = case['sizing']
    if 'watch_bot' in case:
        doc['watch_bot'] = case['watch_bot']
    return doc


def test_u8_f12_generated_replay_and_refusals():
    traces = []
    for case in SPEC['cases']:
        doc, job = document(case), case.get('job', {})
        if 'error' in case:  # 1.2: removed risk keys are rejected while reading the document
            with pytest.raises(ValueError, match=re.escape(case['error'])):
                StrategyFileLoader.load_schema_from_string(yaml.safe_dump(apply_request(doc, job)))
            traces.append({'id': case['id'], 'error': case['error']})
            continue
        schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(apply_request(doc, job)))
        schema.risk.policy = resolve_policy(doc, job)
        gen = LeanCodeGenerator(schema, CodeGenConfig(market='krx', interval='1m', commission_rate=0, slippage=0))
        source = gen.generate(['fixture'], '2026-07-01', '2026-07-01')
        algorithm = next(n for n in ast.parse(source).body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
        methods = [n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name in ('_entry_quantity', '_predict_fill', '_krx_tick', '_priority_exit_reason', '_commission')]
        from kis_backtest.codegen.execution import execution_fill_price
        scope = {'math': math, 'ZoneInfo': ZoneInfo, 'krx_tick_size': krx_tick_size,
                 'execution_fill_price': execution_fill_price}
        exec(compile(ast.fix_missing_locations(ast.Module(body=[ast.ClassDef(name='Sizing', bases=[], keywords=[], body=methods, decorator_list=[])], type_ignores=[])), '<generated sizing>', 'exec'), scope)
        class Portfolio:
            Cash = 1000.0
            TotalPortfolioValue = 1000.0
            Quantity = 0

            def __getitem__(self, _symbol):
                return self
        stub = scope['Sizing']()
        stub.Portfolio = Portfolio()
        stub.entry_prices, stub.high_prices, stub.break_even_high_prices = {}, {}, {}
        stub.krx_instruments = {'fixture': {'market': 'KOSPI', 'product': 'STOCK'}}
        class Symbol(str):
            @property
            def Value(self):
                return str(self)
        symbol = Symbol('fixture')
        stub.Liquidate = lambda *_args, **_kwargs: None
        protection = next(n for n in ast.walk(algorithm) if isinstance(n, ast.If)
                          and 'priority_exit_reason is None' in ast.unparse(n.test) and 'in_warmup' in ast.unparse(n.test))
        _, checks, _ = gen._generate_risk_management()
        windows = [n for n in ast.walk(algorithm) if isinstance(n, ast.Assign) and any(isinstance(t, ast.Name) and t.id == 'entry_signal' for t in n.targets) and '_last_bar_time' in ast.unparse(n)]
        sells = [n for n in ast.walk(algorithm) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute) and n.func.attr == 'Liquidate']
        reason = 'graph exit matched: Sell'
        assert any(any(k.arg == 'tag' and isinstance(k.value, ast.Constant) and k.value.value == reason for k in call.keywords) for call in sells)
        trades = []
        for i, price in enumerate(case['prices']):
            stamp = datetime.fromtimestamp(SPEC['start_ts'] + i * 60, UTC).astimezone(ZoneInfo('Asia/Seoul'))
            stub._last_bar_time = stamp
            holding = stub.Portfolio.Quantity
            stub.Portfolio.TotalPortfolioValue = stub.Portfolio.Cash + holding * price
            local = {'self': stub, 'symbol': symbol, 'price': price, 'holdings': holding, 'entry_signal': True, 'exit_signal': False}
            exec(compile(ast.Module(body=windows, type_ignores=[]), '<generated window>', 'exec'), local)
            if holding == 0 and local['entry_signal']:
                qty = stub._entry_quantity(symbol, price)
                stub.Portfolio.Quantity = qty
                stub.Portfolio.Cash -= qty * price
                stub.entry_prices['fixture'] = price
                stub.high_prices['fixture'] = price
                stub.break_even_high_prices['fixture'] = price
                trades.append(dict(index=i, direction='Buy', quantity=qty, reason='graph entry matched: Buy'))
            priority_reason = stub._priority_exit_reason(holding, price, stamp)
            local.update(priority_exit_reason=priority_reason, in_warmup=False)
            # Execute the actual generated protection block before ordinary exits.
            if holding:
                exec(compile(ast.Module(body=[protection], type_ignores=[]), '<generated protection>', 'exec'), local)
                priority_reason = local['priority_exit_reason']
            if priority_reason is None:
                exec(textwrap.dedent(checks), local)
            if holding and (priority_reason or (local['exit_signal'] and schema.risk.policy['auto_sell'])):
                trades.append(dict(index=i, direction='Sell', quantity=holding, reason=priority_reason or reason))
                stub.Portfolio.Cash += holding * price
                stub.Portfolio.Quantity = 0
        expected = json.loads(json.dumps(case['expected_trades']))
        if case['id'] in ('trailing_stop', 'overlap'):
            expected[-1]['reason'] = 'PROTECT_TRAIL'
        assert trades == expected, case['id']
        traces.append({'id': case['id'], 'trades': trades, 'snapshot': schema.risk.policy})
    if directory := os.environ.get('P6_U8_TRACE_DIR'):
        Path(directory, 'lean-f12.json').write_text(json.dumps(traces, indent=2))


@pytest.mark.asyncio
async def test_u8_unresolved_refused_before_job(tmp_path):
    case = next(c for c in SPEC['cases'] if c['id'] == 'adaptive_exit')
    service = build_backtest_service(tmp_path)
    service.jobs.create = AsyncMock()
    service._run_job = AsyncMock()
    request = BacktestRunRequest(yaml_content=yaml.safe_dump(document(case)), symbols=['005930'], interval='1m', start_date='2026-07-01', end_date='2026-07-01')
    with pytest.raises(LeanBacktestError, match=re.escape(case['error'])):
        await service.submit(request)
    service.jobs.create.assert_not_called()
    service._run_job.assert_not_called()


_OVERNIGHT_REASON = "force_exit_at_hhmm"
_TEMPLATES = Path(__file__).resolve().parents[1] / "templates"


@pytest.mark.parametrize("interval", ["1m", "1d"])
def test_overnight_ban_without_force_exit_is_refused(interval):
    from kis_backtest.core.risk_policy import validate_policy
    policy = resolve_policy({"watch_bot": {"time_window": {"allow_overnight": False}}})
    assert policy["allow_overnight"] is False and policy["force_exit"] is None
    with pytest.raises(ValueError, match=_OVERNIGHT_REASON):
        validate_policy(policy, interval)


def test_overnight_ban_with_force_exit_passes_on_minute_bars():
    from kis_backtest.core.risk_policy import validate_policy
    policy = resolve_policy({"watch_bot": {"time_window": {"allow_overnight": False, "force_exit_at_hhmm": "15:20"}}})
    assert policy["force_exit"] == 15 * 60 + 20
    validate_policy(policy, "1m")


@pytest.mark.parametrize("name", ["surge_breakout_breakeven_1m", "surge_breakout_trailing_1m"])
def test_builtin_surge_templates_pass_policy_validation(name):
    from kis_backtest.core.risk_policy import validate_policy
    doc = yaml.safe_load((_TEMPLATES / f"{name}.kis.yaml").read_text())
    policy = resolve_policy(doc)
    assert policy["force_exit"] == 15 * 60 + 20 and policy["allow_overnight"] is False
    validate_policy(policy, "1m")
