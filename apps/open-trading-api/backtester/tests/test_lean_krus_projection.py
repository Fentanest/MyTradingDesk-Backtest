"""A15/X01 synthetic primary data, emitted fills/costs and fail-closed inputs."""
import hashlib
import json
import struct
from datetime import UTC, date, datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import httpx
import pytest
from kis_backtest.models.market_data import Bar
from lean_backend.equity_data import execution_as_of, minute_labels, project_minutes
from lean_backend.historical_store import (
    CandleStoreError,
    CandleStoreRangeError,
    HistoricalCandleStore,
)
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_service_builder_support import build_test_service
from lean_service_us_request_support import build_us_daily_request


def calendar(start=34200, end=57600):
    return dict(state='confirmed_open', official_schedule=dict(date_admissible=True),
                proof=dict(official=dict(entry=dict(resolved_windows=[
                    dict(code='regular', emission='Continuous', start=start, end=end)]))))


def store_rows(root, market, period, symbol, stamps):
    """Real row/response/proof hashes; tests never read operational data."""
    coordinate = f'candle-store/{market}/{period}/{symbol}.csv'
    raw = b'{"fixture":"retained successful response"}'
    raw_hash = hashlib.sha256(raw).hexdigest()
    raw_ref = f'candle-ingestion/provider-raw/{raw_hash}.json'
    raw_path = root / raw_ref
    raw_path.parent.mkdir(parents=True, exist_ok=True)
    raw_path.write_bytes(raw)
    contents = [f'{ts},100.1234,101.5,99.5,100.5678,10,ls,adjusted' for ts in stamps]
    hashes = [hashlib.sha256(c.encode()).hexdigest() for c in contents]
    proof = dict(coordinate=coordinate, source='ls', price_basis='adjusted', row_content_hashes=hashes,
                 provider_proofs=[dict(provider='ls', endpoint_tr='g3203' if period.endswith('m') else 'g3204',
                     http_status=200, response_hash=raw_hash, raw_response_ref=raw_ref,
                     response_at='2025-01-02T00:00:00Z', end_proof={'kind':'terminal'})])
    payload = json.dumps(proof).encode()
    proof_id = hashlib.sha256(payload).hexdigest()
    proof_path = root / 'candle-ingestion/row-proofs' / f'{proof_id}.json'
    proof_path.parent.mkdir(parents=True, exist_ok=True)
    proof_path.write_bytes(payload)
    path = root / coordinate
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('\n'.join(f'{c},{proof_id},{hashlib.sha256((h+proof_id).encode()).hexdigest()}'
                              for c,h in zip(contents,hashes))+'\n')
    return path, proof_path


def service_for(root):
    store = HistoricalCandleStore(root, 'http://core.test', transport=httpx.MockTransport(
        lambda request: httpx.Response(503, json={}) if request.url.path == '/api/market-calendar'
        else httpx.Response(409, json=dict(status='not_collected', reason='수집 대상 아님'))))
    return build_test_service(root.parent, gateway=object(), candle_store=store)


def test_shared_lean_capabilities_separate_us_minute_order_windows_from_periods():
    table = json.loads((Path(__file__).parents[1]/'lean_backend/backtest_engine_capabilities.json').read_text())
    assert table['lean']['kr']['intervals'] == table['lean']['us']['intervals']
    us = build_us_daily_request()
    for interval in table['lean']['us']['intervals']:
        validate_lean_market_context(us.model_copy(update=dict(interval=interval)))
    for session in [None, 'regular', 'daytime', 'premarket', 'after']:
        validate_lean_market_context(us.model_copy(update=dict(interval='60m', session=session)))
        if session != 'regular':
            with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED'):
                validate_lean_market_context(us.model_copy(update=dict(session=session)))


PARITY = json.loads((Path(__file__).parents[2] / 'contracts/us-minute-chronological-parity-v1.json').read_text())


def weekend_closed(start_et):
    """D528 sibling contract: a Saturday/Sunday trading date (Fri 20:00 .. Sun 19:59 ET) is closed.

    The v1 fixture predates it and still lists Sunday 04:00/19:55 rows as included; the sibling
    contract (``us-minute-daytime-inclusion-contract.json``) declares those closed in both modes."""
    start = datetime.fromisoformat(start_et)
    rollover = 1 if start.hour * 60 + start.minute >= 1200 else 0
    return (start.date() + timedelta(days=rollover)).weekday() >= 5


@pytest.mark.asyncio
@pytest.mark.parametrize('case', PARITY['equity_cases'], ids=lambda case: case['id'])
async def test_us_minutes_match_shared_rust_fixture_through_lean_csv(tmp_path, case):
    from kis_backtest.codegen.generator import emit_equity_data_class

    root = tmp_path / 'data'
    minutes = case['minutes']
    period = f'{minutes}m'
    path = root / 'candle-store' / 'us' / period / 'AAPL.csv'
    path.parent.mkdir(parents=True)
    stamp = lambda value: int(datetime.fromisoformat(value).timestamp())
    path.write_text(''.join(','.join(map(str, [stamp(row['start_et']), *row['ohlcv']])) + '\n'
                            for row in case['rows']))
    service = service_for(root)
    workspace = service._prepare_workspace('chronological')
    start = datetime.fromisoformat(case['rows'][0]['start_et']).date()
    end = datetime.fromisoformat(case['rows'][-1]['start_et']).date()
    token = execution_as_of.set(datetime.fromisoformat(case['as_of_et']))
    try:
        await service._prepare_us_data(workspace=workspace, symbols=['AAPL'], start_date=start,
                                       end_date=end, interval=period, mode='prod')
    finally:
        execution_as_of.reset(token)

    class Data(dict):
        pass
    ns = dict(PythonData=Data, datetime=datetime)
    exec(emit_equity_data_class('USEquity', 'usa', False), ns)
    reader = ns['USEquity']()
    config = type('Config', (), {'Symbol': 'AAPL'})()
    lines = (workspace.data_dir / 'equity/usa/minute/aapl.csv').read_text().splitlines()
    # v1 rows on a weekend trading date are superseded by the D528 sibling contract.
    superseded = [row for row in case['rows'] if row['include'] and weekend_closed(row['start_et'])]
    expected = [row for row in case['rows'] if row['include'] and not weekend_closed(row['start_et'])]
    assert len(lines) == len(expected)
    output = bytearray()
    zone = ZoneInfo('America/New_York')
    for line, fixture_row in zip(lines, expected):
        row = reader.Reader(config, line, None, False)
        visible = int(row.Time.replace(tzinfo=zone).timestamp())
        assert row.Time == row.EndTime
        assert visible == stamp(fixture_row['visible_et'])
        start = visible - minutes * 60
        assert start == stamp(fixture_row['start_et'])
        output.extend(struct.pack('<qq5d', start, visible,
                                  *(row[field] for field in ('Open', 'High', 'Low', 'Close', 'Volume'))))
    digest = hashlib.sha256(output).hexdigest()
    if superseded:  # only the v1 Sunday rows; the digest anchor of those rows moved to the sibling contract
        assert case['id'] == 'daytime_dst_and_visibility'
        assert {datetime.fromisoformat(row['start_et']).strftime('%Y-%m-%d %H:%M') for row in superseded} == {
            '2024-03-10 04:00', '2024-11-03 04:00', '2024-11-03 19:55'}
    else:
        assert digest == case['expected_sha256']
    print(f"LEAN {case['id']} {digest}")


@pytest.mark.asyncio
async def test_intraday_reader_uses_direct_us_file_and_domestic_one_minute_rows(tmp_path):
    root = tmp_path / 'data'
    service = service_for(root)
    day = date(2024, 7, 1)
    us_start = int(datetime(2024, 7, 1, 8, tzinfo=ZoneInfo('America/New_York')).timestamp())
    store_rows(root, 'us', '1m', 'AAPL', [us_start])
    for minutes in [5, 120, 240]:
        with pytest.raises(LeanBacktestError, match=f'native minute backing required: {minutes}m'):
            await service._load_equity_intraday('AAPL', day, day, f'{minutes}m', 'us')
        store_rows(root, 'us', f'{minutes}m', 'AAPL', [us_start])
        bars = await service._load_equity_intraday('AAPL', day, day, f'{minutes}m', 'us')
        assert [(b.time, b.close, b.volume) for b in bars] == [
            (datetime(2024, 7, 1, 8) + timedelta(minutes=minutes), 100.5678, 10)
        ]

    kr_start = int(datetime(2024, 7, 1, 9, 1, tzinfo=ZoneInfo('Asia/Seoul')).timestamp())
    _, proof = store_rows(root, 'krx', '1m', '005930', [kr_start, kr_start + 120])
    store_rows(root, 'krx', '15m', '005930', [kr_start])
    proof.unlink()  # Received rows need no retained proof.
    domestic = await service._load_equity_intraday('005930', day, day, '15m', 'krx')
    assert [(b.time, b.close, b.volume) for b in domestic] == [(datetime(2024, 7, 1, 9, 15), 100.5678, 20)]


def test_domestic_projection_keeps_grid_and_partial_close():
    for month in [1, 7]:
        start = datetime(2024, month, 2, 9, 1)
        bars = [Bar(time=start+timedelta(minutes=n), open=100+n, high=105+n,
                    low=99+n, close=101+n, volume=10) for n in range(3)]
        result = project_minutes(bars, 3, 'krx')
        assert len(result) == 1 and result[0].volume == 30 and result[0].close == 103
        assert result[0].time.minute == 3
        sparse = project_minutes([bars[0], bars[2]], 3, 'krx')
        assert [(b.time,b.open,b.high,b.low,b.close,b.volume) for b in sparse] == [(result[0].time,100,107,99,103,20)]
    day = date(2024, 7, 3)
    labels = minute_labels(day, calendar(end=13*3600), 'us')
    assert max(labels) == int(datetime(2024, 7, 3, 12, 59, tzinfo=ZoneInfo('America/New_York')).timestamp())
    with pytest.raises(ValueError, match='calendar unavailable'):
        minute_labels(day, {}, 'krx')


@pytest.mark.asyncio
async def test_periods_read_native_rows_without_proof(tmp_path):
    root=tmp_path/'data'; service=service_for(root)
    for period, interval, day in [('W','1w',date(2024,5,3)),('M','1mo',date(2024,5,31)),('Y','1y',date(2024,12,31))]:
        stamp=int(datetime.combine(day,datetime.min.time(),UTC).timestamp())
        _,proof=store_rows(root,'us',period,'AAPL',[stamp])
        rows=await service._load_equity_daily('AAPL',day,day,interval,'us')
        assert len(rows)==1 and rows[0].volume==10  # direct W/M/Y, never D synthesis
        proof.unlink()  # a received row needs no retained proof
        again=await service._load_equity_daily('AAPL',day,day,interval,'us')
        assert len(again)==1 and again[0].volume==10


@pytest.mark.asyncio
@pytest.mark.parametrize('market,symbol', [('krx','005930'),('us','AAPL')])
async def test_common_daily_error_cause_and_finality_are_preserved(tmp_path,market,symbol):
    class Store:
        async def fetch_equity(self, **kw):
            assert kw['market']==market and kw['timeframe']=='D'
            raise self.error
    store=Store(); service=build_test_service(tmp_path,gateway=object(),candle_store=store)
    day=date(2026,10,23)
    for error in [CandleStoreRangeError('equity_kr' if market=='krx' else 'equity_us',market,symbol,'D',day,day,
                                      not_collected='수집 대상 아님')]:
        store.error=error
        with pytest.raises(LeanBacktestError) as raised:
            await service._load_equity_daily(symbol,day,day,'1d',market)
        assert raised.value.__cause__ is error
        assert '수집 대상으로 등록' in str(raised.value)


@pytest.mark.asyncio
@pytest.mark.parametrize('interval,label,last_date', [
    ('1d', datetime(2024,5,3), datetime(2024,5,3)),
    ('1w', datetime(2024,5,3), datetime(2024,5,5)),
    ('1mo', datetime(2024,5,31), datetime(2024,5,31)),
    ('1y', datetime(2024,12,31), datetime(2024,12,31)),
])
async def test_primary_period_clock_matches_auxiliary_and_emitted_reader(tmp_path, interval, label, last_date):
    """C1: a period bar is visible at its last date's clock (daily frame: that date), no calendar call."""
    from kis_backtest.codegen.generator import emit_equity_data_class
    from lean_backend.auxiliary import visible_rows
    row = Bar(time=label, open=1, high=3, low=1, close=2, volume=99)
    future = Bar(time=datetime(2027,1,1), open=900, high=999, low=800, close=950, volume=999)
    def authority(request):
        raise AssertionError(f'unexpected transport: {request.method} {request.url}')
    for market, symbol in [('krx', '005930'), ('us', 'AAPL')]:
        store = HistoricalCandleStore(tmp_path / 'data', 'http://core.test',
                                     transport=httpx.MockTransport(authority))
        async def fetch_equity(**kwargs):
            assert kwargs['market'] == market and kwargs['execution'] is True
            return [row, future]
        store.fetch_equity = fetch_equity
        service = build_test_service(tmp_path / market, gateway=object(), candle_store=store)
        workspace = service._prepare_workspace('period-clock')
        start, end = date(2024,1,1), date(2024,12,31)
        warnings = await service._prepare_equity_daily(workspace, [symbol], start, end, interval, 'prod', market)
        assert warnings == []
        projected = await visible_rows(store, [row, future], 'self', interval, interval, start, end, market)
        expected = last_date.replace(hour=16, tzinfo=UTC if market == 'krx' else ZoneInfo('America/New_York'))
        expected = expected.astimezone(UTC).replace(tzinfo=None)
        assert len(projected) == 1 and projected[0][0] == row
        assert projected[0][1] == int(expected.replace(tzinfo=UTC).timestamp())
        path = workspace.data_dir / 'equity' / ('krx' if market == 'krx' else 'usa') / 'daily' / f'{symbol.lower()}.csv'
        lines = path.read_text().splitlines()
        assert len(lines) == 1
        assert '2027' not in lines[0]
        assert [float(value) for value in lines[0].split(',')[1:]] == [1,3,1,2,99]
        class Data(dict):
            # PythonData inherits BaseData.EndTime == Time unless overridden.
            @property
            def EndTime(self):
                return getattr(self, '_end_time', self.Time)

            @EndTime.setter
            def EndTime(self, value):
                self._end_time = value
        ns = dict(PythonData=Data, datetime=datetime)
        exec(emit_equity_data_class('Equity', 'krx' if market == 'krx' else 'usa', True), ns)
        emitted = ns['Equity']().Reader(type('Config', (), {'Symbol':symbol})(), lines[0], None, False)
        assert emitted.Time == emitted.EndTime == expected
        # The post-run price curve consumes the same primary CSV.
        from lean_backend.service import read_cached_daily_equity
        cached = read_cached_daily_equity(path)
        assert cached[0].time == expected and cached[0].close == row.close
        curves = service._load_symbol_curves(workspace=workspace, market=market, symbols=[symbol],
            interval=interval, start_date='2024-01-01', end_date='2025-12-31',
            initial_capital=100, reference_labels=[])
        assert curves == {symbol: {expected.strftime('%Y-%m-%d'): 100}}
        assert emitted['Volume'] == row.volume and emitted['Close'] == row.close


@pytest.mark.asyncio
async def test_us_native_interior_bars_and_full_service_consumer(tmp_path,monkeypatch):
    from lean_service_intraday_completion_support import patch_intraday_backtest_success
    root=tmp_path/'data'; service=service_for(root); day=date(2024,7,1)
    zone=ZoneInfo('America/New_York')
    starts = [datetime(2024, 3, 1, 9, 30, tzinfo=zone), datetime(2024, 7, 1, 9, 30, tzinfo=zone)]
    store_rows(root, 'us', '5m', 'AAPL', [int(start.timestamp()) for start in starts])
    request=build_us_daily_request().model_copy(update=dict(interval='5m',session='daytime',start_date='2024-07-01',end_date='2024-07-01',
        yaml_content=(Path(__file__).parents[1]/'templates/sma_crossover.kis.yaml').read_text()))
    patch_intraday_backtest_success(service,monkeypatch)  # executor only; prep/generation/format are real
    result=await service._perform_backtest('us-minute-consumer',request)
    assumptions = result['assumptions']
    assert assumptions['interval'] == '5m'
    assert assumptions['session'] == assumptions['order_window'] == 'daytime'
    assert assumptions['input_minute_mode'] == 'chronological_with_daytime'
    assert assumptions['input_contract_version'] == 2
    assert result['assumptions']['commission_rates']['AAPL']>0
    code=next(service._job_workspace_root('us-minute-consumer').rglob('main.py')).read_text()
    assert '/Data/equity/usa/minute/{symbol}.csv' in code and 'SetAccountCurrency("USD")' in code


def test_unproved_in_session_label_is_not_silently_dropped():
    start=datetime(2024,7,1,9,30,tzinfo=ZoneInfo('America/New_York'))
    row=Bar(time=start.replace(tzinfo=None)+timedelta(seconds=30),open=1,high=1,low=1,close=1,volume=0)
    with pytest.raises(ValueError,match='unproved minute label'):
        project_minutes([row],3,'us',native=True)


def test_w4_sparse_three_minute_values_and_empty_bucket():
    start = datetime(2024,7,1,9,1)
    market = 'krx'
    bars = [Bar(time=start.replace(tzinfo=None),open=10,high=12,low=9,close=11,volume=2),
            Bar(time=(start+timedelta(minutes=2)).replace(tzinfo=None),open=11,high=15,low=10,close=14,volume=3),
            Bar(time=(start+timedelta(minutes=6)).replace(tzinfo=None),open=77,high=79,low=70,close=78,volume=0)]
    result = project_minutes(bars,3,market)
    assert [(b.open,b.high,b.low,b.close,b.volume) for b in result] == [(10,15,9,14,5),(77,79,70,78,0)]
    assert [b.time for b in result] == [datetime(2024,7,1,9,3),datetime(2024,7,1,9,9)]


@pytest.mark.parametrize('market,zone,clock', [('krx','Asia/Seoul',(9,1)),('us','America/New_York',(9,30))])
def test_w4c_closed_minutes_skip_only_the_last_open_bucket(market,zone,clock):
    start=datetime(2026,11,11,*clock,tzinfo=ZoneInfo(zone))
    bars=[Bar(time=(start+timedelta(minutes=n)).replace(tzinfo=None),open=o,high=h,low=lo,close=c,volume=v)
          for n,o,h,lo,c,v in [(0,10,12,9,11,2),(2,11,15,10,14,3),(3,20,21,19,20,4)]]
    as_of=start+timedelta(minutes=3 if market=='krx' else 4)
    if market == 'us':
        bars = [Bar(time=start.replace(tzinfo=None),open=10,high=15,low=9,close=14,volume=5), bars[2]]
    result=project_minutes(bars,3,market,native=market == 'us',as_of=as_of)
    assert [(b.open,b.high,b.low,b.close,b.volume) for b in result]==[(10,15,9,14,5)]
    assert result[0].time==datetime(2026,11,11,9,3 if market=='krx' else 33)


@pytest.mark.asyncio
async def test_one_execution_captures_as_of_once_for_all_minute_reads(tmp_path,monkeypatch):
    from types import SimpleNamespace

    from lean_backend import equity_data
    from lean_backend import service as service_module
    clock=[datetime(2024,7,1,13,34,tzinfo=UTC)]
    class Clock(datetime):
        @classmethod
        def now(cls,zone=None): return clock[0]
    monkeypatch.setattr(service_module,'datetime',Clock)
    monkeypatch.setattr(equity_data,'datetime',Clock)
    service=service_for(tmp_path/'data')
    bars=[Bar(time=datetime(2024,7,1,9,30),open=10,high=12,low=9,close=11,volume=2),
          Bar(time=datetime(2024,7,1,9,33),open=20,high=22,low=19,close=21,volume=3)]
    async def execute(job,request):
        first=project_minutes(bars,3,'us',native=True)
        clock[0]=datetime(2024,7,1,13,40,tzinfo=UTC)
        second=project_minutes(bars,3,'us',native=True)
        assert [(b.time,b.close,b.volume) for b in first]==[(datetime(2024,7,1,9,33),11,2)]
        assert first == second
        return {}
    monkeypatch.setattr(service,'_perform_backtest_with_input',execute)
    request=build_us_daily_request().model_copy(update={'interval':'3m','start_date':'2024-07-01','end_date':'2024-07-01'})
    await service._perform_backtest('one-asof',request)
    assert equity_data.execution_as_of.get() is None


@pytest.mark.asyncio
async def test_us_index_year_midyear_start_keeps_reader_auxiliary_and_runtime_values(tmp_path):
    """Jan-1 is a synthesized year label; an in-year start retains that year."""
    import yaml
    from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
    from kis_backtest.file.loader import StrategyFileLoader
    from lean_backend.auxiliary import prepare, visible_rows
    root = tmp_path / 'data'
    path = root / 'candle-store/index/us/M/SPI@SPX.csv'
    path.parent.mkdir(parents=True)
    inputs = [
        (datetime(2023,1,1,tzinfo=UTC), (900,902,899,901,1)),
        (datetime(2024,1,1,tzinfo=UTC), (10,13,9,12,2)),
        (datetime(2024,12,1,tzinfo=UTC), (12,18,11,17,3)),
        (datetime(2025,1,1,tzinfo=UTC), (20,25,19,24,5)),
        (datetime(2025,12,1,tzinfo=UTC), (24,28,23,27,7)),
        (datetime(2026,1,1,tzinfo=UTC), (9000,9002,8999,9001,1.5)),
    ]
    path.write_text(''.join(f'{int(day.timestamp())},'+','.join(map(str, values))+'\n' for day,values in inputs))
    def reject(request):
        raise AssertionError(f'unexpected transport: {request.url}')
    store = HistoricalCandleStore(root, 'http://unused', transport=httpx.MockTransport(reject))
    start, end = date(2024,6,1), date(2025,12,31)
    bars = await store.fetch_index(market='us', symbol='spx', timeframe='1y', start_date=start, end_date=end)
    expected = [(10,18,9,17,5), (20,28,19,27,12)]
    values = lambda rows: [(r.open,r.high,r.low,r.close,r.volume) for r in rows]
    assert [bar.time for bar in bars] == [datetime(2024,1,1),datetime(2025,1,1)]
    assert values(bars) == expected
    projected = await visible_rows(store,bars,'spx','1y','1y',start,end,'us')
    assert values([bar for bar,_ in projected]) == expected
    assert [datetime.fromtimestamp(ts,UTC) for _,ts in projected] == [
        datetime(2024,12,31,21,tzinfo=UTC),datetime(2025,12,31,21,tzinfo=UTC)]
    service = build_test_service(tmp_path,gateway=object(),candle_store=store)
    workspace = service._prepare_workspace('midyear-index')
    await prepare(store,workspace,['AAPL'],[('spx','1y')],'1y',start,end,equity_market='us')
    auxiliary = workspace.data_dir/'auxiliary'/LeanCodeGenerator._series_key('spx','1y')/'aapl.csv'
    assert [list(map(float,line.split(',')[1:])) for line in auxiliary.read_text().splitlines()] == [list(x) for x in expected]
    # A valid native equity Y input supplies the benchmark's exact C1 clock.
    stock = root/'candle-store/us/Y/AAPL.csv'
    stock.parent.mkdir(parents=True)
    stock.write_text(''.join(f'{int(datetime(year,12,31,tzinfo=UTC).timestamp())},50,60,40,55,1\n' for year in (2024,2025)))
    await prepare(store,workspace,['AAPL'],[('self','1y')],'1d',start,end,equity_market='us')
    doc = {'version':'1.2','metadata':{'name':'year scope'},'strategy':{'id':'year_scope',
        'indicators':[{'id':'beta','alias':'b','params':{'period':2}}],
        'entry':{'conditions':[{'indicator':'b','operator':'greater_than','value':0,'series_timeframe':'1y'}]}}}
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(doc),{})
    await service._prepare_runtime_benchmark_data(workspace,schema,CodeGenConfig(market='us',interval='1d'),
                                                  ['AAPL'],start,end)
    runtime = workspace.data_dir/'index/us/1y/spx.aux.csv'
    rows = runtime.read_text().splitlines()
    assert [row.split(',')[0] for row in rows] == ['20241231 21:00:00','20251231 21:00:00']
    assert [list(map(float,line.split(',')[1:])) for line in rows] == [list(x) for x in expected]


@pytest.mark.asyncio
@pytest.mark.parametrize('market,family,symbol,physical', [
    ('krx','equity','005930','005930'), ('us','equity','AAPL','AAPL'),
    ('krx','index','kospi','001'), ('us','index','spx','SPI@SPX'),
])
@pytest.mark.parametrize('period,start,end,labels', [
    ('D',date(2024,6,2),date(2024,6,10),[date(2024,6,1),date(2024,6,3),date(2024,6,11)]),
    ('W',date(2024,6,5),date(2024,6,16),[date(2024,6,3),date(2024,6,10),date(2024,6,17)]),
    ('M',date(2024,6,15),date(2024,7,31),[date(2024,6,1),date(2024,7,1),date(2024,8,1)]),
    ('Y',date(2024,6,1),date(2025,12,31),[date(2024,1,1),date(2025,1,1),date(2026,1,1)]),
])
async def test_reader_and_projection_share_period_overlap_selection(
    tmp_path, market, family, symbol, physical, period, start, end, labels,
):
    from lean_backend.auxiliary import visible_rows
    root = tmp_path/'data'
    annual_index = (market,family,period) == ('us','index','Y')
    backing = 'M' if annual_index else period
    directory = root/'candle-store'
    if family == 'index':
        directory /= 'index'
    path = directory/market/backing/f'{physical}.csv'
    path.parent.mkdir(parents=True)
    values = [(10,12,9,11,1),(20,22,19,21,2),(900,902,899,901,99)]
    path.write_text(''.join(f'{int(datetime.combine(day,datetime.min.time(),UTC).timestamp())},'
                    +','.join(map(str,ohlcv))+'\n' for day,ohlcv in zip(labels,values)))
    def reject(request):
        raise AssertionError(f'unexpected transport: {request.url}')
    store = HistoricalCandleStore(root,'http://unused',transport=httpx.MockTransport(reject))
    reader = store.fetch_index if family == 'index' else store.fetch_equity
    rows = await reader(market=market,symbol=symbol,timeframe=period,start_date=start,end_date=end)
    # R2-1: every W/M/Y label names its whole period, including the start period.
    # D still excludes the day before start; future periods start after end.
    expected = values[1:2] if period == "D" else values[:2]
    actual = lambda items: [(row.open,row.high,row.low,row.close,row.volume) for row in items]
    assert actual(rows) == expected
    timeframe = {'D':'1d','W':'1w','M':'1mo','Y':'1y'}[period]
    projected = await visible_rows(store,rows,symbol if family=='index' else 'self',
                                   timeframe,timeframe,start,end,market)
    assert actual([row for row,_ in projected]) == expected


@pytest.mark.asyncio
@pytest.mark.parametrize('market,target', [('krx','self'),('us','self'),('krx','kospi'),('us','spx')])
@pytest.mark.parametrize('timeframe,label,end,available,next_label', [
    ('1w',datetime(2024,6,3),date(2024,6,5),datetime(2024,6,9),datetime(2024,6,10)),
    ('1mo',datetime(2024,6,1),date(2024,6,15),datetime(2024,6,30),datetime(2024,7,1)),
    ('1y',datetime(2024,1,1),date(2024,6,15),datetime(2024,12,31),datetime(2025,1,1)),
])
async def test_partial_end_period_excludes_the_unsettled_period_and_later_periods(
    market,target,timeframe,label,end,available,next_label,
):
    from lean_backend.auxiliary import visible_rows
    current = Bar(time=label,open=10,high=12,low=9,close=11,volume=7)
    future = Bar(time=next_label,open=900,high=902,low=899,close=901,volume=99)
    projected = await visible_rows(None,[current,future],target,timeframe,timeframe,label.date(),end,market)
    assert projected == []
    # The same physical row appears at the full period's close.
    closed = await visible_rows(None,[current,future],target,timeframe,timeframe,label.date(),available.date(),market)
    expected = available.replace(hour=16, tzinfo=UTC if market == "krx" else ZoneInfo("America/New_York"))
    assert closed == [(current, int(expected.timestamp()))]
