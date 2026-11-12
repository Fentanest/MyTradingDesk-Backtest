"""A15/X01 synthetic primary data, emitted fills/costs and fail-closed inputs."""
import hashlib
import json
from datetime import UTC, date, datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

import httpx
import pytest

from lean_backend.equity_data import minute_labels, project_minutes
from lean_backend.historical_store import CandleStoreError, CandleStoreRangeError, HistoricalCandleStore
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_service_builder_support import build_test_service
from lean_service_us_request_support import build_us_daily_request
from kis_backtest.models.market_data import Bar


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


def test_same_capability_intervals_and_regular_session_only():
    table = json.loads((Path(__file__).parents[1]/'lean_backend/backtest_engine_capabilities.json').read_text())
    assert table['lean']['kr']['intervals'] == table['lean']['us']['intervals']
    us = build_us_daily_request()
    for interval in table['lean']['us']['intervals']:
        validate_lean_market_context(us.model_copy(update=dict(interval=interval)))
    for session in ['daytime','premarket','after']:
        with pytest.raises(LeanBacktestError, match='LEAN_MARKET_CONTEXT_UNSUPPORTED'):
            validate_lean_market_context(us.model_copy(update=dict(session=session)))


@pytest.mark.asyncio
async def test_us_minute_csv_reader_keeps_regular_edges_and_sparse_bucket(tmp_path):
    from kis_backtest.codegen.generator import emit_equity_data_class
    root = tmp_path/'data'
    zone = ZoneInfo('America/New_York')
    start = datetime(2024,7,1,9,30,tzinfo=zone)
    stamps = [int((start+timedelta(minutes=n)).timestamp()) for n in [-1,0,1,2,3,4,385,386,387,388,389,390]]
    path, proof = store_rows(root,'us','1m','AAPL',stamps)
    service = service_for(root)
    day = start.date()
    workspace = service._prepare_workspace('synthetic')
    await service._prepare_us_data(workspace=workspace,symbols=['AAPL'],start_date=day,end_date=day,interval='5m',mode='prod')
    lines = (workspace.data_dir/'equity/usa/minute/aapl.csv').read_text().splitlines()
    assert [row.split(',')[0] for row in lines] == ['20240701 09:35','20240701 16:00']
    assert all(row.endswith(',50') for row in lines)
    class Data(dict):
        pass
    ns = dict(PythonData=Data,datetime=datetime)
    exec(emit_equity_data_class('USEquity','usa',False),ns)
    row = ns['USEquity']().Reader(type('Config',(),{'Symbol':'AAPL'})(),lines[0],None,False)
    assert row.Time == datetime(2024,7,1,9,35) and row['Close'] == 100.5678
    # Received rows remain usable when an interior minute is absent.
    _,proof = store_rows(root,'us','1m','AAPL',stamps[:3]+stamps[4:])
    sparse = await service._load_equity_intraday('AAPL',day,day,'5m','us')
    assert [(b.time, b.volume) for b in sparse] == [(datetime(2024,7,1,9,35),40), (datetime(2024,7,1,16),50)]
    # Received rows need no retained proof: deleting it changes nothing.
    proof.unlink()
    bars = await service._load_equity_intraday('AAPL',day,day,'1m','us')
    assert len(bars) == 9 and bars[0].volume == 10


@pytest.mark.parametrize('market,zone,clock', [('krx','Asia/Seoul',(9,1)),('us','America/New_York',(9,30))])
def test_common_minute_projection_grid_dst_and_partial_close(market,zone,clock):
    for month in [1,7]:
        start = datetime(2024,month,2,*clock,tzinfo=ZoneInfo(zone))
        bars = [Bar(time=(start+timedelta(minutes=n)).replace(tzinfo=None),open=100+n,high=105+n,
                    low=99+n,close=101+n,volume=10) for n in range(3)]
        expected = {int((start+timedelta(minutes=n)).timestamp()) for n in range(3)}
        result = project_minutes(bars,3,market)
        assert len(result)==1 and result[0].volume==30 and result[0].close==103
        assert result[0].time.minute == (3 if market=='krx' else 33)
        sparse = project_minutes([bars[0],bars[2]],3,market)
        assert [(b.time,b.open,b.high,b.low,b.close,b.volume) for b in sparse] == [(result[0].time,100,107,99,103,20)]
    day=date(2024,7,3)
    labels=minute_labels(day,calendar(end=13*3600),'us')
    assert max(labels)==int(datetime(2024,7,3,12,59,tzinfo=ZoneInfo('America/New_York')).timestamp())
    with pytest.raises(ValueError,match='calendar unavailable'):
        minute_labels(day,{},market)


@pytest.mark.asyncio
async def test_native_120_240_required_and_cross_session_refused(tmp_path):
    root=tmp_path/'data'; service=service_for(root); day=date(2024,7,1)
    for minutes in [120,240]:
        with pytest.raises(LeanBacktestError,match='native minute backing required'):
            await service._load_equity_intraday('AAPL',day,day,f'{minutes}m','us')
        stamp=int(datetime(2024,7,1,8,tzinfo=ZoneInfo('America/New_York')).timestamp())
        store_rows(root,'us',f'{minutes}m','AAPL',[stamp])
        with pytest.raises(LeanBacktestError,match='crosses selected session boundary'):
            await service._load_equity_intraday('AAPL',day,day,f'{minutes}m','us')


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
    from lean_backend.auxiliary import visible_rows
    from kis_backtest.codegen.generator import emit_equity_data_class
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
        expected = last_date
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
    for minutes in [120,240]:
        stamp=int(datetime(2024,7,1,12,tzinfo=zone).timestamp())
        store_rows(root,'us',f'{minutes}m','AAPL',[stamp])
        bars=await service._load_equity_intraday('AAPL',day,day,f'{minutes}m','us')
        assert bars[0].time.hour==12+minutes//60 and bars[0].volume==10
    starts=[datetime(2024,3,1,9,30,tzinfo=zone),datetime(2024,7,1,9,30,tzinfo=zone)]
    stamps=[int((start+timedelta(minutes=n)).timestamp()) for start in starts for n in [0,2,4]]
    store_rows(root,'us','1m','AAPL',stamps)
    request=build_us_daily_request().model_copy(update=dict(interval='5m',start_date='2024-07-01',end_date='2024-07-01',
        yaml_content=(Path(__file__).parents[1]/'templates/sma_crossover.kis.yaml').read_text()))
    patch_intraday_backtest_success(service,monkeypatch)  # executor only; prep/generation/format are real
    result=await service._perform_backtest('us-minute-consumer',request)
    assert result['assumptions']['interval']=='5m' and result['assumptions']['session']=='regular'
    assert result['assumptions']['commission_rates']['AAPL']>0
    code=next(service._job_workspace_root('us-minute-consumer').rglob('main.py')).read_text()
    assert '/Data/equity/usa/minute/{symbol}.csv' in code and 'SetAccountCurrency("USD")' in code


def test_unproved_in_session_label_is_not_silently_dropped():
    start=datetime(2024,7,1,9,30,tzinfo=ZoneInfo('America/New_York'))
    expected={int((start+timedelta(minutes=n)).timestamp()) for n in range(3)}
    row=Bar(time=start.replace(tzinfo=None)+timedelta(seconds=30),open=1,high=1,low=1,close=1,volume=0)
    with pytest.raises(ValueError,match='unproved minute label'):
        project_minutes([row],3,'us')


@pytest.mark.parametrize('market,zone,clock', [('krx','Asia/Seoul',(9,1)),('us','America/New_York',(9,30))])
def test_w4_sparse_three_minute_values_and_empty_bucket(market,zone,clock):
    start = datetime(2024,7,1,*clock,tzinfo=ZoneInfo(zone))
    bars = [Bar(time=start.replace(tzinfo=None),open=10,high=12,low=9,close=11,volume=2),
            Bar(time=(start+timedelta(minutes=2)).replace(tzinfo=None),open=11,high=15,low=10,close=14,volume=3),
            Bar(time=(start+timedelta(minutes=6)).replace(tzinfo=None),open=77,high=79,low=70,close=78,volume=0)]
    result = project_minutes(bars,3,market)
    assert [(b.open,b.high,b.low,b.close,b.volume) for b in result] == [(10,15,9,14,5),(77,79,70,78,0)]
    assert [b.time for b in result] == [datetime(2024,7,1,9,3 if market=='krx' else 33),datetime(2024,7,1,9,9 if market=='krx' else 39)]


@pytest.mark.parametrize('market,zone,clock', [('krx','Asia/Seoul',(9,1)),('us','America/New_York',(9,30))])
def test_w4c_closed_minutes_skip_only_the_last_open_bucket(market,zone,clock):
    start=datetime(2026,11,11,*clock,tzinfo=ZoneInfo(zone))
    bars=[Bar(time=(start+timedelta(minutes=n)).replace(tzinfo=None),open=o,high=h,low=lo,close=c,volume=v)
          for n,o,h,lo,c,v in [(0,10,12,9,11,2),(2,11,15,10,14,3),(3,20,21,19,20,4)]]
    as_of=start+timedelta(minutes=3 if market=='krx' else 4)
    result=project_minutes(bars,3,market,as_of=as_of)
    assert [(b.open,b.high,b.low,b.close,b.volume) for b in result]==[(10,15,9,14,5)]
    assert result[0].time==datetime(2026,11,11,9,3 if market=='krx' else 33)


@pytest.mark.asyncio
async def test_one_execution_captures_as_of_once_for_all_minute_reads(tmp_path,monkeypatch):
    from lean_backend import service as service_module, equity_data
    from types import SimpleNamespace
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
        first=project_minutes(bars,3,'us')
        clock[0]=datetime(2024,7,1,13,40,tzinfo=UTC)
        second=project_minutes(bars,3,'us')
        assert [(b.time,b.close,b.volume) for b in first]==[(datetime(2024,7,1,9,33),11,2)]
        assert first == second
        return {}
    monkeypatch.setattr(service,'_perform_backtest_with_input',execute)
    request=build_us_daily_request().model_copy(update={'interval':'3m','start_date':'2024-07-01','end_date':'2024-07-01'})
    await service._perform_backtest('one-asof',request)
    assert equity_data.execution_as_of.get() is None
