"""Rust forming_tests/series_loader/u28c representative inputs, through LEAN codegen."""
import ast
import math
import textwrap
from collections import deque
from datetime import UTC, date, datetime
from types import SimpleNamespace
from unittest.mock import AsyncMock

import pytest
import yaml
from kis_backtest.codegen.generator import (
    CodeGenConfig,
    LeanCodeGenerator,
    collect_series_references,
)
from kis_backtest.file.loader import StrategyFileLoader
from lean_backend.forming import forming_rows, prepare_forming
from lean_backend.historical_store import HistoricalCandleStore

D10 = 1788998400
T1 = 1788999900


def test_market_forming_specs_table_lookup_and_equivalence():
    from zoneinfo import ZoneInfo

    from lean_backend.forming import MARKET_FORMING_SPECS, market_forming_spec
    assert MARKET_FORMING_SPECS['kr'] is MARKET_FORMING_SPECS['krx']
    assert market_forming_spec('unknown') is MARKET_FORMING_SPECS['krx']
    assert market_forming_spec('us').lean_dir == 'usa'
    assert market_forming_spec('us').minute_zone == ZoneInfo('America/New_York')
    assert market_forming_spec('us').lower_labels_are_starts is True
    assert market_forming_spec('krx').lean_dir == 'krx'
    assert market_forming_spec('krx').minute_zone == ZoneInfo('Asia/Seoul')
    assert market_forming_spec('krx').daily_bucket_zone == UTC
    assert market_forming_spec('krx').lower_labels_are_starts is False
    # 표 조회를 거쳐도 두 시장의 forming 결과는 같다.
    rows = [(D10, (100, 105, 99, 102, 3)), (D10 + 900, (102, 110, 101, 108, 2))]
    expected = [rows[0], (D10 + 900, (100, 110, 99, 108, 5))]
    assert forming_rows([r[0] for r in rows], rows, '1d', '15m', 'us') == expected
    assert forming_rows([r[0] for r in rows], rows, '1d', '15m', 'krx') == expected


def generator(reference='forming', timeframe='1d', indicator='close', indicator_id='volume_sma'):
    document = {'version': '1.0', 'metadata': {'name': 'C2'}, 'strategy': {
        'id': 'c2', 'category': 'swing',
        'indicators': ([{'id': indicator_id, 'alias': 'average', 'params': {'direction':'up'} if indicator_id == 'consecutive' else {'period': 2}}] if indicator == 'average' else []),
        'entry': {'conditions': [{'indicator': indicator, 'operator': 'greater_than', 'value': 100,
                                'series_target': 'self', 'series_timeframe': timeframe, 'candle_reference': reference}]},
        'exit': {'conditions': []}}}
    return LeanCodeGenerator(StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document)), CodeGenConfig(interval='15m'))


def runtime(gen, monkeypatch, tmp_path):
    class Symbol(str):
        Value = property(str)
    symbol = Symbol('s')
    stub = SimpleNamespace(_forming_inputs={}, _forming_missing=set(), _forming_closed={},
                           indicators={symbol: {}}, prev_values={symbol: {}}, candlesticks={},
                           series_px={symbol: {}}, value_history={symbol: {}})
    scope = {'math': math, 'datetime': datetime, 'deque': deque}
    for node in ast.parse(textwrap.dedent(gen._generate_forming_helpers())).body:
        exec(compile(ast.Module(body=[node], type_ignores=[]), '<forming helper>', 'exec'), scope)
        setattr(stub, node.name, lambda *args, fn=scope[node.name]: fn(stub, *args))
    original = open
    def mapped(path, *args, **kwargs):
        path = str(path)
        if path.startswith('/Data/'):
            path = tmp_path / path.removeprefix('/Data/')
        elif path.startswith('/Results/'):
            path = tmp_path / path.removeprefix('/Results/')
        return original(path, *args, **kwargs)
    monkeypatch.setattr('builtins.open', mapped)
    return stub, symbol


def row(stamp, close, volume=7):
    return SimpleNamespace(Time=stamp, Open=100, High=112, Low=99, Close=close, Volume=volume)


def evaluate(gen, stub, symbol, stamp, **values):
    scope = {'self': stub, 'symbol': symbol, 'bar': row(stamp, 50), 'price': 50, 'math': math, **values}
    exec(textwrap.dedent(gen._generate_single_condition(gen.schema.entry, 'gate')), scope)
    return bool(scope['gate_signal'])


@pytest.mark.parametrize('market', ['krx', 'us'])
def test_c2_rust_aggregate_and_future_invariance(market):
    rows = [(D10, (100,105,99,102,3)), (D10+900, (102,110,101,108,2)), (D10+86400, (200,201,199,200,4))]
    expected = [rows[0], (D10+900, (100,110,99,108,5)), rows[2]]
    assert forming_rows([r[0] for r in rows], rows, '1d', '15m', market) == expected
    assert forming_rows([D10], rows + [(D10+172800, (900,999,800,999,99))], '1d', '15m', market) == expected[:1]
    zeros = [(D10, (77,77,77,77,0)), (D10+900, (10,12,9,11,5)), (D10+1800, (50,50,50,50,0))]
    assert forming_rows([r[0] for r in zeros], zeros, '1d', '15m', market) == [zeros[0], zeros[1], (D10+1800, (10,12,9,11,5))]
    assert forming_rows([D10], rows, '15m', '15m', market) == []


def test_c2_rust_week_month_boundaries():
    mon = 1788739200
    rows = [(mon,(10,15,9,12,100)), (mon+86400,(12,20,11,18,50)), (mon+7*86400,(30,31,29,30,10))]
    assert forming_rows([r[0] for r in rows],rows,'1w','1d','krx') == [rows[0],(mon+86400,(10,20,9,18,150)),rows[2]]
    assert forming_rows([r[0] for r in rows],rows,'1mo','1d','krx')[-1] == (mon+7*86400,(10,31,9,30,160))


def test_c2_rust_mixed_missing_counts_once_and_never_closed_fallback(monkeypatch, tmp_path):
    gen = generator()
    stub, symbol = runtime(gen, monkeypatch, tmp_path)
    at = datetime(2026,9,10,9,25)
    key = gen._series_key('self','1d')
    stub.series_px[symbol][key] = {'Close': 200}
    stub._forming_inputs[(symbol,key)] = {at:row(at,95), datetime(2026,9,11,9,25):row(datetime(2026,9,11,9,25),120)}
    assert not evaluate(gen,stub,symbol,at)
    assert evaluate(generator('last_closed'),stub,symbol,at)
    absent = datetime(2026,9,10,9,40)
    assert not evaluate(gen,stub,symbol,absent)
    assert not evaluate(gen,stub,symbol,absent)
    import json
    from pathlib import Path
    spec = json.loads((Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures/U3-acceptance.json').read_text())
    expected = next(c for c in spec['cases'] if c['id'] == 'forming')['forming_expectation']
    assert evaluate(gen,stub,symbol,absent) == expected['without_lower_rows']
    assert f'forming 자료 없음 {len(stub._forming_missing)}회' == expected['data_warning']
    # Run the exact shared U3 strategy/input too (daily base, monthly forming,
    # primary close200, no auxiliary rows), matching Rust u3_tests.rs.
    case = next(c for c in spec['cases'] if c['id'] == 'forming')
    fixture_root = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'
    document = yaml.safe_load((fixture_root/'F08-legacy-stage.kis.yaml').read_text())
    document['strategy'].update(case['strategy'])
    shared_gen = LeanCodeGenerator(StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document)), CodeGenConfig(interval='1d'))
    shared_stub, shared_symbol = runtime(shared_gen, monkeypatch, tmp_path)
    shared_key = shared_gen._series_key('self','1mo')
    shared_stub._forming_inputs[(shared_symbol,shared_key)] = {}
    assert evaluate(shared_gen,shared_stub,shared_symbol,datetime.fromtimestamp(T1,UTC).replace(tzinfo=None),price=200) == expected['without_lower_rows']
    assert f'forming 자료 없음 {len(shared_stub._forming_missing)}회' == expected['data_warning']
    stub._forming_inputs[(symbol,key)][at] = row(at,110)
    assert evaluate(gen,stub,symbol,at)
    # Same timestamp as final availability: forming stays the aggregate, while
    # the closed consumer receives the provider final. Neither switches values.
    at_end = datetime(2026,9,11,1)
    stub._forming_inputs[(symbol,key)][at_end] = row(at_end,95)
    stub.series_px[symbol][key] = {'Close':120}
    assert not evaluate(gen,stub,symbol,at_end)
    assert evaluate(generator('last_closed'),stub,symbol,at_end)
    gen.schema.exit = gen.schema.entry.model_copy(update={'candle_reference':'last_closed'})
    assert collect_series_references(gen.schema)[('self','1d')] == {'forming','last_closed'}
    tree = ast.parse(gen.generate(['005930'],'2026-09-01','2026-09-30'))
    algorithm = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == 'Algorithm')
    end_method = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == 'OnEndOfAlgorithm')
    namespace = {}
    exec(compile(ast.Module(body=[end_method], type_ignores=[]), '<forming result>', 'exec'), namespace)
    stub._bar_equity = []
    stub.Debug = lambda message: pytest.fail(message)
    namespace['OnEndOfAlgorithm'](stub)
    assert json.loads((tmp_path/'data_warnings.json').read_text()) == [expected['data_warning']]
    primary = generator(timeframe='context')
    primary.schema.entry.value = 0
    base_stub, base_symbol = runtime(primary, monkeypatch, tmp_path)
    assert evaluate(primary, base_stub, base_symbol, at, price=200)
    assert base_stub._forming_missing == set()
    # u28c period-close source input: US September daily=95, monthly final=120.
    end = int(datetime(2026,9,30,20,tzinfo=UTC).timestamp())
    assert forming_rows([end],[(end,(95,95,95,95,1))],'1mo','1d','us') == [(end,(95,95,95,95,1))]


def test_c2_indicator_recomputes_closed_plus_one_forming(monkeypatch,tmp_path):
    gen = generator(indicator='average')
    stub,symbol = runtime(gen,monkeypatch,tmp_path)
    key = gen._series_key('self','1d')
    at = datetime(2026,9,10,9,25)
    stub._forming_closed[symbol] = {key:[row(datetime(2026,9,9),200,200)]}
    stub._forming_inputs[(symbol,key)] = {at:row(at,110,10)}
    assert evaluate(gen,stub,symbol,at)  # (200+10)/2=105 >100
    # At the period close Rust replaces the same-time final with the aggregate.
    stub._forming_closed[symbol][key].append(row(at,120,999))
    values, _ = getattr(stub, '_forming_values_' + key)(symbol, row(at,110,10))
    assert values['average'] == 105
    stub._forming_inputs[(symbol,key)][at] = row(at,110,0)
    assert not evaluate(gen,stub,symbol,at)  # (200+0)/2=100
    assert stub.indicators[symbol] == {}  # forming did not advance closed state
    # A closed consumer sharing the alias must still see an unready indicator
    # as NaN after forming has removed the source-wide readiness wait.
    gen.schema.indicators[0].id = 'sma'
    stub.indicators[symbol]['average'] = SimpleNamespace(IsReady=False, Current=SimpleNamespace(Value=200))
    scope = {'self':stub, 'symbol':symbol, 'math':math}
    exec(textwrap.dedent(gen._generate_indicator_values()), scope)
    assert math.isnan(scope['average'])
    consecutive = generator(indicator='average', indicator_id='consecutive')
    cstub, csymbol = runtime(consecutive, monkeypatch, tmp_path)
    cstub._forming_closed[csymbol] = {key:[row(datetime(2026,9,9),100)]}
    values, _ = getattr(cstub, '_forming_values_' + key)(csymbol, row(at,110))
    assert values['average'] == 1  # one rise from the closed100 to forming110


@pytest.mark.asyncio
async def test_c2_rust_forming_only_without_upper_and_missing_peer(monkeypatch,tmp_path):
    gen = generator()
    store = HistoricalCandleStore(tmp_path/'data','http://unused')
    work = SimpleNamespace(data_dir=tmp_path/'workspace')
    primary = work.data_dir/'equity/krx/minute/s.csv'
    primary.parent.mkdir(parents=True)
    primary.write_text('20260910 09:00,100,105,99,102,3\n20260910 09:15,102,110,101,108,2\n')
    await prepare_forming(store,work,['s'],collect_series_references(gen.schema),'15m',date(2026,9,1),date(2026,9,30),'krx',AsyncMock(return_value=[]))
    key = gen._series_key('self','1d')
    assert (work.data_dir/'auxiliary'/key/'s.forming.csv').read_text().splitlines() == ['20260910 09:00:00,100.0,105.0,99.0,102.0,3.0','20260910 09:15:00,100.0,110.0,99.0,108.0,5.0']
    assert (work.data_dir/'auxiliary'/key/'s.csv').read_text() == ''
    # US daily date notation must enter the bucket at its C1 ET close, not
    # UTC midnight (which would mix September 1 into August's aggregate).
    daily = work.data_dir/'equity/usa/daily/s.csv'
    daily.parent.mkdir(parents=True)
    daily.write_text('20260831,100,100,100,100,1\n20260901,110,110,110,110,2\n20260930,95,95,95,95,3\n')
    await prepare_forming(store,work,['s'],{('self','1mo'):{'forming'}},'1d',date(2026,8,1),date(2026,9,30),'us',AsyncMock(return_value=[]))
    assert (work.data_dir/'auxiliary/self_1mo/s.forming.csv').read_text().splitlines() == [
        '20260831 00:00:00,100.0,100.0,100.0,100.0,1.0',
        '20260901 00:00:00,110.0,110.0,110.0,110.0,2.0',
        '20260930 00:00:00,110.0,110.0,95.0,95.0,5.0']
    (daily.parent/'s2.csv').write_text(daily.read_text())
    async def optional_upper(**kwargs):
        return ([SimpleNamespace(time=datetime(2026,8,1),open=200,high=200,low=200,close=200,volume=1)]
                if kwargs['symbol'] == 's' else [])
    store.fetch_equity = optional_upper
    await prepare_forming(store,work,['s','s2'],{('self','1mo'):{'forming'}},'1d',date(2026,8,1),date(2026,9,30),'us',AsyncMock(return_value=[]))
    assert (work.data_dir/'auxiliary/self_1mo/s.csv').read_text().splitlines() == ['20260831 20:00:00,200,200,200,200,1']
    assert (work.data_dir/'auxiliary/self_1mo/s2.csv').read_text() == ''
    # Read actual projected bytes via the generated runtime helper.
    stub,symbol = runtime(gen,monkeypatch,work.data_dir)
    assert evaluate(gen,stub,symbol,datetime(2026,9,10,9,15))
    # A named peer indicator keeps its own 200 instead of borrowing 110.
    cond = gen.schema.entry.model_copy(update={'value':None,'compare_to':'peer','operator':'equal'})
    gen._alias_series['peer'] = 'series_qqq_1d'
    gen._collect_all_indicator_outputs = lambda:[('peer','value')]
    scope={'self':stub,'symbol':symbol,'bar':row(datetime(2026,9,10,9,15),50),'price':50,'peer':200,'math':math}
    exec(textwrap.dedent(gen._generate_single_condition(cond,'gate')),scope)
    assert scope['gate_signal'] is False
    scope['peer']=math.nan
    exec(textwrap.dedent(gen._generate_single_condition(cond,'gate')),scope)
    assert scope['gate_signal'] is False


@pytest.mark.parametrize('market', ['krx','us'])
def test_w4_intraday_forming_values_boundaries_and_missing_notice(market,monkeypatch,tmp_path):
    # CSV availability labels: KRX 09:01 end, US 09:01 end of stored 09:00 start.
    start = D10 + 60
    rows = [(start,(77,79,70,78,0)),(start+120,(10,12,9,11,2)),
            (start+180,(11,15,10,14,3)),(start+240,(500,500,500,500,0)),
            (D10+3600,(14,16,12,15,1)),(D10+3660,(20,22,19,21,4))]
    base = [r[0] for r in rows] + [D10+7260]
    expected = [(start,(78,78,78,78,0)), rows[1],
                (start+180,(10,15,9,14,5)),(start+240,(10,15,9,14,5)),
                (D10+3600,(10,16,9,15,6)),rows[-1]]
    projected = forming_rows(base,rows,'60m','1m',market)
    assert projected == expected
    assert forming_rows([base[2]],rows,'60m','1m',market) == expected[2:3]
    gen = generator(timeframe='60m')
    stub,symbol = runtime(gen,monkeypatch,tmp_path)
    key = gen._series_key('self','60m')
    stub._forming_inputs[(symbol,key)] = {datetime.fromtimestamp(at,UTC).replace(tzinfo=None):row(datetime.fromtimestamp(at,UTC).replace(tzinfo=None),v[3],v[4]) for at,v in projected}
    at = datetime.fromtimestamp(base[-1],UTC).replace(tzinfo=None)
    stub.series_px[symbol][key] = {'Close':200}
    assert not evaluate(gen,stub,symbol,at)
    assert f'forming 자료 없음 {len(stub._forming_missing)}회' == 'forming 자료 없음 1회'


@pytest.mark.asyncio
@pytest.mark.parametrize('market', ['krx','us'])
async def test_w4_intraday_forming_preparation_without_upper(market,monkeypatch,tmp_path):
    gen = generator(timeframe='60m')
    gen = LeanCodeGenerator(gen.schema, CodeGenConfig(interval='1m',market='us' if market=='us' else 'kr'))
    work = SimpleNamespace(data_dir=tmp_path/'workspace')
    primary = work.data_dir/'equity'/('usa' if market=='us' else 'krx')/'minute/s.csv'
    primary.parent.mkdir(parents=True)
    primary.write_text('20260910 09:31,90,90,90,90,10000\n20260910 09:33,150,150,150,150,10000\n')
    store = SimpleNamespace(fetch_equity=AsyncMock(side_effect=AssertionError("equity_reader must be used")))
    await prepare_forming(store,work,['s'],collect_series_references(gen.schema),'1m',date(2026,9,10),date(2026,9,10),market,AsyncMock(return_value=[]))
    key = gen._series_key('self','60m')
    assert (work.data_dir/'auxiliary'/key/'s.csv').read_text() == ''
    projected = [line.split(',') for line in (work.data_dir/'auxiliary'/key/'s.forming.csv').read_text().splitlines()]
    assert [(cols[0],tuple(map(float,cols[1:]))) for cols in projected] == [
        ('20260910 09:31:00',(90,90,90,90,10000)),
        ('20260910 09:33:00',(90,150,90,150,20000))]
    stub,symbol = runtime(gen,monkeypatch,work.data_dir)
    assert not evaluate(gen,stub,symbol,datetime(2026,9,10,9,31))
    assert evaluate(gen,stub,symbol,datetime(2026,9,10,9,33))


@pytest.mark.asyncio
@pytest.mark.parametrize('day', [date(2024,3,6),date(2024,7,1)])
@pytest.mark.parametrize('minutes,native', [(60,True),(120,True),(60,False)])
async def test_w4c_forming_uses_native_phase_or_lower_rows_without_closed_fallback(tmp_path,day,minutes,native):
    from datetime import timedelta
    from zoneinfo import ZoneInfo

    from lean_backend.service import LeanBacktestError
    from test_lean_krus_projection import service_for, store_rows
    zone=ZoneInfo('America/New_York')
    start=datetime.combine(day,datetime.min.time(),zone).replace(hour=9,minute=30)
    checkpoint=start+timedelta(minutes=30 if minutes==60 else 90)
    root=tmp_path/'data';service=service_for(root)
    stamps=[int(at.timestamp()) for at in [start,checkpoint]]
    path,_=store_rows(root,'us','1m','AAPL',stamps)
    path.write_text(f'{stamps[0]-900},777,777,777,777,70\n{stamps[0]},10,12,9,11,2\n{stamps[1]},11,15,10,14,3\n')
    if native:
        prior=start-timedelta(days=1 if day.month==3 else 3)
        store_rows(root,'us',f'{minutes}m','AAPL',[int(prior.timestamp()),stamps[0],stamps[0]+minutes*60])
        closed=await service._load_equity_intraday('AAPL',day,day,f'{minutes}m','us')
        assert closed[0].time==(start+timedelta(minutes=minutes)).replace(tzinfo=None)
    else:
        with pytest.raises(LeanBacktestError, match=f'native minute backing required: {minutes}m'):
            await service._load_equity_intraday('AAPL',day,day,f'{minutes}m','us')
    primary=await service._load_equity_intraday('AAPL',day,day,'1m','us')
    work=service._prepare_workspace('w4c-grid')
    target=work.data_dir/'equity/usa/minute/aapl.csv';target.parent.mkdir(parents=True,exist_ok=True)
    target.write_text(''.join(b.time.strftime('%Y%m%d %H:%M:%S')+','+','.join(str(getattr(b,f)) for f in ('open','high','low','close','volume'))+'\n' for b in primary))
    await prepare_forming(service.candle_store,work,['AAPL'],{('self',f'{minutes}m'):{'forming'}},'1m',day,day,'us',service._load_equity_intraday)
    actual=(work.data_dir/f'auxiliary/self_{minutes}m/aapl.forming.csv').read_text().splitlines()[-1].split(',')
    assert tuple(map(float,actual[1:]))==((10,15,9,14,5) if native else (11,15,10,14,3))


@pytest.mark.asyncio
async def test_w4c_mixed_closed_and_forming_requires_the_missing_upper_file(tmp_path):
    from lean_backend.service import LeanBacktestError
    from test_lean_krus_projection import service_for
    gen=generator()
    gen.schema.exit=gen.schema.entry.model_copy(update={'candle_reference':'last_closed'})
    references=collect_series_references(gen.schema)
    assert references[('self','1d')]=={'forming','last_closed'}
    service=service_for(tmp_path/'data')
    workspace=service._prepare_workspace('mixed-missing')
    closed_refs=[ref for ref,kinds in references.items() if kinds!={'forming'}]
    with pytest.raises(LeanBacktestError,match='SERIES_INPUT_UNAVAILABLE') as raised:
        await service._prepare_auxiliary_data(workspace,['005930'],closed_refs,'1m',date(2026,9,10),date(2026,9,10),'krx')
    assert raised.value.__cause__ is not None
    assert 'forming' not in str(raised.value).lower()
    assert not (workspace.data_dir/'auxiliary/self_1d/005930.csv').exists()


@pytest.mark.parametrize('market', ['us','krx'])
def test_closed_native_phase_is_independent_of_future_rows_and_labels(market):
    from zoneinfo import ZoneInfo
    zone=ZoneInfo('America/New_York' if market=='us' else 'Asia/Seoul')
    def at(h,m): return int(datetime(2024,7,1,h,m,tzinfo=zone).timestamp())
    rows=[(at(10,10),(5,6,4,5,3)),(at(10,35),(5,5,5,5,0))]
    future=rows+[(at(10,50),(500,600,400,500,99))]
    # US labels are starts; KR labels are ends. Both future candidates are unclosed at t.
    future_label=at(10,30) if market=='us' else at(11,30)
    closed_label=at(9,30) if market=='us' else at(10,30)
    for labels,expected in [([], (5,6,4,5,3)),([closed_label], (5,5,5,5,0))]:
        normal=forming_rows([r[0] for r in rows],rows,'60m','1m',market,labels)
        changed=forming_rows([r[0] for r in rows],future,'60m','1m',market,labels+[future_label])
        assert normal[-1] == (at(10,35),expected)
        assert normal == changed


def test_domestic_native_end_phase_preserves_value():
    from zoneinfo import ZoneInfo
    def at(h,m): return int(datetime(2024,7,1,h,m,tzinfo=ZoneInfo('Asia/Seoul')).timestamp())
    rows=[(at(9,10),(10,12,9,11,2)),(at(9,30),(11,15,10,14,3))]
    expected=[rows[0],(at(9,30),(10,15,9,14,5))]
    assert forming_rows([r[0] for r in rows],rows,'60m','1m','krx',[at(8,30)]) == expected
    assert forming_rows([r[0] for r in rows],rows,'60m','1m','krx',[at(8,30),at(9,30),at(10,30)]) == expected


@pytest.mark.asyncio
@pytest.mark.parametrize('stage',['upper','lower','labels'])
async def test_d2_forming_read_errors_never_become_absent_rows(tmp_path,stage):
    from lean_backend.historical_store import CandleStoreDataError
    from lean_backend.service import LeanBacktestError
    work=SimpleNamespace(data_dir=tmp_path/'workspace')
    daily=stage=='lower'
    primary=work.data_dir/('equity/usa/daily/aapl.csv' if daily else 'equity/usa/minute/aapl.csv')
    primary.parent.mkdir(parents=True)
    primary.write_text('20260901,90,90,90,90,1\n20260902,100,100,100,100,2\n' if daily else '20260910 09:31,90,90,90,90,1\n20260910 09:33,100,100,100,100,2\n')
    original=primary.read_bytes()
    async def fetch(**kwargs):
        if stage=='lower' and kwargs['timeframe']=='1d':raise CandleStoreDataError('actual lower read failed')
        return []
    async def labels(*args):raise CandleStoreDataError('actual native label read failed')
    async def equity_reader(*args):
        if stage=='upper':
            try:raise CandleStoreDataError('actual upper read failed')
            except CandleStoreDataError as error:raise LeanBacktestError('source read failed') from error
        return []
    store=SimpleNamespace(fetch_equity=fetch,fetch_index=fetch,has_equity_period=lambda *args:stage=='labels',native_minute_labels=labels)
    target,tf,base=('spx','1mo','1d') if daily else ('self','60m','1m')
    with pytest.raises((CandleStoreDataError,LeanBacktestError)) as failure:
        await prepare_forming(store,work,['AAPL'],{(target,tf):{'forming'}},base,date(2026,9,1),date(2026,9,30),'us',equity_reader)
    assert 'read failed' in str(failure.value)
    assert primary.read_bytes()==original


@pytest.mark.asyncio
async def test_d2_forming_wrapped_range_absence_keeps_available_primary_values(tmp_path):
    from lean_backend.historical_store import CandleStoreRangeError
    from lean_backend.service import LeanBacktestError
    work=SimpleNamespace(data_dir=tmp_path/'workspace')
    path=work.data_dir/'equity/usa/minute/aapl.csv';path.parent.mkdir(parents=True)
    path.write_text('20260910 09:31,90,90,90,90,1\n20260910 09:33,100,100,100,100,2\n')
    async def reader(*args):
        try:raise CandleStoreRangeError('equity_us','us','AAPL','60m',date(2026,9,10),date(2026,9,10))
        except CandleStoreRangeError as error:raise LeanBacktestError('upper unavailable') from error
    await prepare_forming(SimpleNamespace(fetch_equity=None),work,['AAPL'],{('self','60m'):{'forming'}},'1m',date(2026,9,10),date(2026,9,10),'us',reader)
    result=work.data_dir/'auxiliary/self_60m/aapl.forming.csv'
    assert [tuple(map(float,line.split(',')[1:])) for line in result.read_text().splitlines()]==[(90.,90.,90.,90.,1.),(90.,100.,90.,100.,3.)]


@pytest.mark.asyncio
@pytest.mark.parametrize('state', ['missing', 'directory', 'stat_error'])
@pytest.mark.parametrize('consumer', ['presence', 'fetch'])
async def test_review_historical_source_metadata_keeps_io_and_absence_distinct(tmp_path, monkeypatch, state, consumer):
    from pathlib import Path

    import httpx
    from lean_backend.historical_store import (
        CandleStoreDataError,
        CandleStoreRangeError,
    )
    requests = []
    def missing_response(request):
        requests.append(request)
        return httpx.Response(409, json={'status':'not_collected','reason':'offline missing'})
    store = HistoricalCandleStore(tmp_path/'data', 'http://offline.invalid', transport=httpx.MockTransport(missing_response))
    path = store.root/'krx/15m/005930.csv'
    path.parent.mkdir(parents=True)
    if state == 'directory':
        path.mkdir()
    elif state == 'stat_error':
        path.write_text('1788743700,100,101,99,100,7\n')
        original = Path.stat
        def denied(self, *args, **kwargs):
            if self == path:
                raise PermissionError('synthetic stat denied')
            return original(self, *args, **kwargs)
        monkeypatch.setattr(Path, 'stat', denied)
    async def read():
        if consumer == 'presence':
            return store.has_equity_period('krx', '005930', '15m')
        return await store.fetch_equity(market='krx', symbol='005930', timeframe='15m',
            start_date=date(2026,9,7), end_date=date(2026,9,7), execution=True)
    if state == 'missing':
        if consumer == 'presence':
            assert await read() is False
            assert requests == []
        else:
            with pytest.raises(CandleStoreRangeError):
                await read()
            assert len(requests) == 1
    else:
        expected = 'not a regular file' if state == 'directory' else 'stat failed.*synthetic stat denied'
        with pytest.raises(CandleStoreDataError, match=expected):
            await read()
        assert requests == [], 'I/O damage must not enter the missing-input request path'


@pytest.mark.asyncio
@pytest.mark.parametrize(('window', 'expected_labels'), [
    (None, ['regular']), ('regular', ['regular']), ('daytime', ['daytime', 'regular']),
])
async def test_d528_forming_native_labels_admit_daytime_only_for_the_daytime_order_window(tmp_path, monkeypatch, window, expected_labels):
    from zoneinfo import ZoneInfo

    import lean_backend.forming as forming
    from lean_backend.equity_data import execution_order_window
    et = ZoneInfo('America/New_York')
    stamps = {'daytime': int(datetime(2026, 3, 2, 21, 0, tzinfo=et).timestamp()),   # Mon 21:00 ET (daytime)
              'regular': int(datetime(2026, 3, 3, 10, 0, tzinfo=et).timestamp()),
              'weekend': int(datetime(2026, 3, 7, 10, 0, tzinfo=et).timestamp())}   # Saturday: closed for both modes
    work = SimpleNamespace(data_dir=tmp_path / 'workspace')
    primary = work.data_dir / 'equity/usa/minute/aapl.csv'
    primary.parent.mkdir(parents=True)
    primary.write_text('20260303 10:01:00,1,1,1,1,1\n')
    async def labels(*args, **kwargs):
        return list(stamps.values())
    store = SimpleNamespace(fetch_equity=AsyncMock(return_value=[]), fetch_index=AsyncMock(return_value=[]),
                            has_equity_period=lambda *args, **kwargs: True, native_minute_labels=labels)
    seen = []
    monkeypatch.setattr(forming, 'forming_rows', lambda base, lower, tf, base_tf, market, native_labels=(): seen.append(list(native_labels)) or [])
    token = execution_order_window.set(window)
    try:
        await prepare_forming(store, work, ['AAPL'], {('self', '60m'): {'forming'}}, '1m',
                              date(2026, 3, 3), date(2026, 3, 3), 'us', AsyncMock(return_value=[]))
    finally:
        execution_order_window.reset(token)
    assert seen == [[stamps[name] for name in expected_labels]]
