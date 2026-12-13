"""Shared offline B2 (a)/(b); core calendar is mocked, no broker/runtime calls."""
import copy
import hashlib
import json
from datetime import UTC, date, datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import httpx
import pytest
from kis_backtest.models.market_data import Bar
from lean_backend.historical_store import CandleStoreRangeError, HistoricalCandleStore
from lean_backend.provider_gaps import GapInput, compact, current
from lean_backend.service import resample_daily_bars, write_equity_csv

FIXTURE = json.loads((Path(__file__).parents[4] / 'tests/fixtures/provider-gaps.json').read_text())


def _us_5m_state(tmp_path):
    day = date(2026, 9, 9)
    zone = ZoneInfo('America/New_York')
    base = next(item for item in FIXTURE['state']['items'].values()
                if item['status'] == 'detected_unhandled' and not item['conflicting_observations'])
    state = copy.deepcopy(FIXTURE['state'])
    state.update(items={}, events=[])
    timestamps = {}
    for session, hour, minute in [('regular', 4, 0), ('after', 19, 55), ('daytime', 20, 0)]:
        wall = datetime(2026, 9, 9, hour, minute, tzinfo=zone)
        stamp = int(wall.timestamp())
        timestamps[hour, minute] = str(stamp)
        row = {'date': '20260909', 'high': '1', 'loctime': (wall + timedelta(minutes=5)).strftime('%H%M%S')}
        raw = compact({'g3203OutBlock1': [row]})
        response_sha = hashlib.sha256(raw).hexdigest()
        raw_ref = f'candle-ingestion/provider-raw/{response_sha}.json'
        path = tmp_path / raw_ref
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        item = copy.deepcopy(base)
        o = item['observation']
        o.update(market='us', venue='us', session=session, symbol='AAPL', period='5m', provider='ls',
                 tr_id='g3203', price_basis='provider_intraday', date=day.isoformat(), timestamp=stamp,
                 raw_row=row, row_hash_version='provider-json-row-v1', raw_row_sha256=hashlib.sha256(compact(row)).hexdigest(),
                 response_sha256=response_sha, raw_response_ref=raw_ref)
        o['source_evidence'].update(response_sha256=response_sha, raw_response_ref=raw_ref)
        label = f'label:{day}:{stamp}'
        identity = hashlib.sha256(compact([o[k] for k in ('market', 'venue', 'session', 'symbol', 'period', 'provider', 'tr_id', 'price_basis')] + [label])).hexdigest()
        item['id'] = identity
        state['items'][identity] = item

    state_path = tmp_path / 'shared/provider-bad-rows/state.json'
    state_path.parent.mkdir(parents=True)
    state_path.write_text(json.dumps(state))
    request = SimpleNamespace(start_date=day.isoformat(), end_date=day.isoformat(), symbols=['AAPL'], market='us', session='regular', interval='5m')
    return day, zone, timestamps, request


@pytest.mark.asyncio
async def test_b26_us_5m_gaps_follow_input_window_and_use_exact_start_labels(tmp_path, monkeypatch):
    day, zone, timestamps, request = _us_5m_state(tmp_path)
    gap = GapInput(tmp_path, request)
    gap.observe_prepared('us', 'AAPL', '5m', [], [], minutes=5)
    summary = gap.result()
    assert summary['determinate'] is True
    assert summary['unhandled_count'] == 2
    assert {entry['bucket'] for entry in summary['items']} == {timestamps[4, 0], timestamps[19, 55]}

    def calendar(_):
        windows = [{'code': code, 'start': start * 60, 'end': (start + 5) * 60, 'emission': 'Continuous'}
                   for code, start in [('premarket', 240), ('after', 1195), ('daytime_pm', 1200)]]
        return httpx.Response(200, json={'state': 'confirmed_open', 'proof': {'official': {'entry': {'resolved_windows': windows}}}})

    store = HistoricalCandleStore(tmp_path, 'http://core.test', transport=httpx.MockTransport(calendar))
    assert await gap.explained(store, 'us', 'AAPL', '5m', {day})
    present = Bar(time=datetime(2026, 9, 9, 4), open=100, high=100, low=100, close=100, volume=10)
    gap_with_present = GapInput(tmp_path, request)
    gap_with_present.observe_prepared('us', 'AAPL', '5m', [present], [], minutes=5)
    assert {entry['bucket'] for entry in gap_with_present.result()['items']} == {timestamps[19, 55]}

    from lean_backend.preroll import current as preroll
    from lean_backend.service import LeanBacktestService

    async def fetch_equity(**kwargs):
        assert kwargs == dict(market='us', symbol='AAPL', timeframe='5m',
                              start_date=day, end_date=day, execution=True)
        return [present]

    def select(rows, market, symbol, timeframe, target, *, minute_end_label):
        assert (market, symbol, timeframe, target, minute_end_label) == ('us', 'AAPL', '5m', 'self', True)
        assert [bar.time for bar in rows] == [datetime(2026, 9, 9, 4, 5)]
        return [(rows[0], int(rows[0].time.replace(tzinfo=zone).timestamp()))]

    auxiliary_gap = GapInput(tmp_path, SimpleNamespace(**(vars(request) | {'interval': '1m'})))
    observations = []
    observe = auxiliary_gap.observe_prepared

    def record_observation(market, symbol, period, bars, selected, *, minutes):
        observations.append((market, symbol, period, bars, minutes))
        observe(market, symbol, period, bars, selected, minutes=minutes)

    monkeypatch.setattr(auxiliary_gap, 'observe_prepared', record_observation)
    service = LeanBacktestService(gateway=None, jobs=None, workspace_root=tmp_path,
                                  data_root=tmp_path, candle_store=SimpleNamespace(fetch_equity=fetch_equity))
    workspace = SimpleNamespace(data_dir=tmp_path / 'lean-data')
    tokens = [(current, current.set(auxiliary_gap)), (preroll, preroll.set(SimpleNamespace(select=select)))]
    try:
        await service._prepare_auxiliary_data(workspace, ['AAPL'], [('self', '5m')], '1m', day, day, 'us')
    finally:
        for context, token in reversed(tokens):
            context.reset(token)
    assert observations == [('us', 'AAPL', '5m', [present], 5)]
    summary = auxiliary_gap.result()
    assert summary['determinate'] is True and summary['unhandled_count'] == 1
    assert {entry['bucket'] for entry in summary['items']} == {timestamps[19, 55]}
    [auxiliary_csv] = workspace.data_dir.glob('auxiliary/*/aapl.csv')
    assert auxiliary_csv.read_text().startswith('20260909 04:05:00,')


@pytest.mark.asyncio
async def test_b26_closed_only_range_has_no_provider_gap_diagnosis(tmp_path):
    day = date(2026, 9, 12)
    request = SimpleNamespace(start_date=day.isoformat(), end_date=day.isoformat(),
                              symbols=['AAPL'], market='us', session='regular', interval='5m')
    state_path = tmp_path / 'shared/provider-bad-rows/state.json'
    state_path.parent.mkdir(parents=True)
    state_path.write_text(json.dumps(FIXTURE['state'] | {'items': {}, 'events': []}))
    gaps = GapInput(tmp_path, request)

    def calendar(req):
        assert req.url.params['date'] == day.isoformat()
        return httpx.Response(200, json={'state': 'confirmed_closed', 'proof': {'proof_id': 'offline-closed'}})

    store = HistoricalCandleStore(tmp_path, 'http://core.test', transport=httpx.MockTransport(calendar))
    assert await gaps.explained(store, 'us', 'AAPL', '5m', {day})  # Closed file edges are still explained.
    assert gaps.result()['unhandled_count'] == 0
    with pytest.raises(ValueError, match='no eligible signal bars in requested window'):
        await gaps.require_signal(store)


def setup(root, request):
    def write(name, value):
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value)
    write('shared/provider-bad-rows/state.json', json.dumps(FIXTURE['state']))
    for name, raw in FIXTURE['pages'].items():
        write(name, raw)
    write('candle-store/krx/D/005930.csv', ''.join(f'{int(datetime.fromisoformat(d).replace(tzinfo=UTC).timestamp())},100,100,100,100,10\n' for d in FIXTURE['normal_dates']))
    gaps = GapInput(root, SimpleNamespace(start_date=request[0], end_date=request[1], symbols=['005930'], session='J', interval='1d'))

    def handler(req):
        if req.url.path == '/api/market-calendar':
            day = req.url.params['date']
            state = 'confirmed_open' if day in FIXTURE['calendar_open_dates'] else 'confirmed_closed' if day in FIXTURE['calendar_closed_dates'] else 'unverified'
            return httpx.Response(200, json=dict(state=state, proof={'proof_id': 'offline-calendar'}))
        return httpx.Response(409, json=dict(status='not_collected', reason='offline missing'))
    return gaps, HistoricalCandleStore(root, 'http://core.test', transport=httpx.MockTransport(handler))


@pytest.mark.asyncio
async def test_edges_only_allow_exact_explanation_and_result_is_frozen(tmp_path):
    gaps, store = setup(tmp_path, FIXTURE['request_a'])
    # Review §4 exact (a): no older warmup row may mask leading-edge slack.
    csv = tmp_path/'candle-store/krx/D/005930.csv'
    first = int(datetime(2026,8,10,tzinfo=UTC).timestamp())
    csv.write_text(''.join(line+'\n' for line in csv.read_text().splitlines() if int(line.split(',')[0]) >= first))
    token = current.set(gaps)
    try:
        bars = await store.fetch_equity(market='krx', symbol='005930', timeframe='D', start_date=date(2026,8,3), end_date=date(2026,8,21))
        assert len(gaps.final_bars('005930', bars, '1d')) == 5
        await gaps.require_signal(store)
        saved = gaps.result()
        assert {k:saved[k] for k in FIXTURE['expected_a']} == FIXTURE['expected_a']
        assert len(next(g for g in saved['items'] if g['bucket']=='2026-08-04')['raw_row_sha256s']) == 2
        (tmp_path/'shared/provider-bad-rows/state.json').write_text('broken')
        assert gaps.result() == saved
        from lean_backend.jobs import JobStore
        jobs = JobStore(tmp_path/'jobs')
        await jobs.create(job_id='gap-job', strategy_name='offline', symbols=['005930'], start_date='2026-08-03', end_date='2026-08-21', interval='1d')
        await jobs.update('gap-job', state='completed', result={'provider_gaps': saved})
        assert (await JobStore(tmp_path/'jobs').get('gap-job')).result['provider_gaps'] == saved
        # A broken gap state no longer rejects the run: the summary is indeterminate and empty.
        broken = GapInput(tmp_path, gaps.request).result()
        assert broken['determinate'] is False and broken['items'] == [] and broken['unhandled_count'] == 0
        gaps.state['items'] = {}
        gaps.summary['items'] = []
        with pytest.raises(CandleStoreRangeError):
            await store.fetch_equity(market='krx', symbol='005930', timeframe='D', start_date=date(2026,8,3), end_date=date(2026,8,21))
    finally:
        current.reset(token)


@pytest.mark.asyncio
@pytest.mark.parametrize('interval', ['1d', '1w', '1mo'])
async def test_all_request_gap_with_only_warmup_fails_after_final_transform(tmp_path, interval):
    gaps, store = setup(tmp_path, FIXTURE['request_b'])
    token = current.set(gaps)
    try:
        bars = await store.fetch_equity(market='krx', symbol='005930', timeframe='D', start_date=date(2026,7,31), end_date=date(2026,8,7))
        # A partial derived period containing a bad D must never become a signal.
        source = bars + ([Bar(time=datetime(2026,8,4),open=100,high=100,low=100,close=100,volume=10)] if interval != '1d' else [])
        final = gaps.final_bars('005930', resample_daily_bars(source, interval), interval)
        assert not any(date(2026,8,3) <= b.time.date() <= date(2026,8,31) for b in final)
        output = tmp_path/'input.csv'
        write_equity_csv(final, output, daily=True, market='krx')
        assert '202608' not in output.read_text()
        from lean_codegen_render_test_support import render_generated_code
        code = render_generated_code('1d')
        assert 'if not data.ContainsKey(symbol):' in code
        assert 'fillForward=True' not in code and 'fillForward = True' not in code
        with pytest.raises(ValueError, match='요청 구간 전체가 공급자 오류 빈칸'):
            await gaps.require_signal(store)
    finally:
        current.reset(token)


def refetch_fixture(item, *, completed=False):
    request = dict(observation_revision=item['observation_revision'], request_id='u4-refetch', state='queued',
                   queued_at='2026-11-02T02:00:00Z', started_at=None, last_attempt_at=None,
                   completed_at=None, next_retry_at=None, result=None)
    if completed:
        request.update(state='completed', started_at='2026-11-02T02:00:01Z', last_attempt_at='2026-11-02T02:00:01Z',
                       completed_at='2026-11-02T02:00:02Z', result=dict(outcome='still_invalid', reason=None,
                       result_ref=dict(request_id='u4-refetch', artifact_sha256='a'*64), response_sha256='b'*64, provider_document_id='c'*64))
    return request


@pytest.mark.parametrize('invalid', [dict(request_id='', queued_at=None), dict(request_id=''), dict(queued_at=None)])
def test_u4_b2_malformed_refetch_makes_the_summary_indeterminate_without_failing(tmp_path, invalid):
    gaps, _ = setup(tmp_path, FIXTURE['request_a'])
    state = json.loads(json.dumps(FIXTURE['state']))
    item = next(i for i in state['items'].values() if i['status']=='detected_unhandled')
    item['refetch'] = refetch_fixture(item) | invalid
    (tmp_path/'shared/provider-bad-rows/state.json').write_text(json.dumps(state))
    summary = GapInput(tmp_path, gaps.request).result()
    assert summary['determinate'] is False and summary['items'] == []


@pytest.mark.asyncio
@pytest.mark.parametrize('phase', ['queued', 'current_completed', 'past_completed'])
async def test_u4_b2_valid_current_and_historical_refetch_remain_loadable(tmp_path, phase):
    gaps, store = setup(tmp_path, FIXTURE['request_a'])
    state = copy.deepcopy(FIXTURE['state'])
    item = next(i for i in state['items'].values() if i['status']=='detected_unhandled')
    item['refetch'] = refetch_fixture(item, completed=phase!='queued')
    if phase=='past_completed':
        prior = copy.deepcopy(item)
        state['events'].append(dict(sequence=1, item_id=item['id'], kind='refetch_finished', at='2026-11-02T02:00:02Z',
                                    actor='recheck_service', ledger_request_id=None, reason=None, item=prior))
        item['observation_revision'] += 1
        item['revision'] += 1
    (tmp_path/'shared/provider-bad-rows/state.json').write_text(json.dumps(state))
    valid = GapInput(tmp_path, gaps.request)
    token = current.set(valid)
    try:
        bars = await store.fetch_equity(market='krx', symbol='005930', timeframe='D', start_date=date(2026,8,3), end_date=date(2026,8,21))
        assert len(valid.final_bars('005930', bars, '1d')) == 5
        await valid.require_signal(store)
        assert valid.result()['unhandled_count']==9
    finally:
        current.reset(token)


@pytest.mark.asyncio
@pytest.mark.parametrize('metadata', ['broken_json', 'malformed_refetch'])
async def test_c_indeterminate_metadata_preserves_real_values_but_never_bypasses_corrupt_csv(tmp_path, metadata):
    from lean_backend.historical_store import CandleStoreDataError
    from lean_backend.jobs import JobStore
    gaps, store = setup(tmp_path, FIXTURE['request_a'])
    state_path = tmp_path/'shared/provider-bad-rows/state.json'
    if metadata == 'broken_json':
        state_path.write_text('broken')
    else:
        state = json.loads(json.dumps(FIXTURE['state']))
        item = next(i for i in state['items'].values() if i['status']=='detected_unhandled')
        item['refetch'] = refetch_fixture(item) | {'request_id':''}
        state_path.write_text(json.dumps(state))
    # This isolates metadata classification from the fixture's absent trailing
    # week, whose independent range-insufficient contract remains unchanged.
    request = SimpleNamespace(**vars(gaps.request))
    request.start_date, request.end_date = '2026-08-10', '2026-08-14'
    unknown = GapInput(tmp_path,request)
    token = current.set(unknown)
    csv = tmp_path/'candle-store/krx/D/005930.csv'
    original = csv.read_bytes()
    try:
        bars = await store.fetch_equity(market='krx',symbol='005930',timeframe='D',
            start_date=date(2026,8,10),end_date=date(2026,8,14))
        assert [b.time.date().isoformat() for b in bars] == [d for d in FIXTURE['normal_dates'] if '2026-08-10' <= d <= '2026-08-14']
        assert [(b.open,b.high,b.low,b.close,b.volume) for b in bars] == [(100.,100.,100.,100.,10.)]*5
        assert csv.read_bytes() == original
        summary = unknown.result()
        assert summary['determinate'] is False and summary['items'] == []
        jobs = JobStore(tmp_path/'jobs-unknown')
        await jobs.create(job_id='unknown',strategy_name='offline',symbols=['005930'],start_date='2026-08-10',end_date='2026-08-14',interval='1d')
        await jobs.update('unknown',state='completed',result={'provider_gaps':summary})
        restored = (await JobStore(tmp_path/'jobs-unknown').get('unknown')).result['provider_gaps']
        assert restored == summary and restored['determinate'] is False
        csv.write_text('not-a-valid-candle\n')
        with pytest.raises(CandleStoreDataError, match='expected 6 or 10 columns'):
            await store.fetch_equity(market='krx',symbol='005930',timeframe='D',
                start_date=date(2026,8,10),end_date=date(2026,8,14))
    finally:
        current.reset(token)


@pytest.mark.asyncio
async def test_c_range_error_keeps_original_reason_across_context_manager(tmp_path):
    from contextlib import contextmanager
    @contextmanager
    def scope():
        yield
    gaps, store = setup(tmp_path,FIXTURE['request_a'])
    (tmp_path/'shared/provider-bad-rows/state.json').write_text('broken')
    token = current.set(GapInput(tmp_path,gaps.request))
    try:
        with pytest.raises(CandleStoreRangeError) as failure:
            with scope():
                await store.fetch_equity(market='krx',symbol='005930',timeframe='D',
                    start_date=date(2026,8,3),end_date=date(2026,8,21))
        assert failure.value.not_collected == 'offline missing'
        assert (failure.value.asset,failure.value.market,failure.value.symbol,failure.value.timeframe) == ('equity_kr','krx','005930','D')
        assert 'range insufficient' in str(failure.value) and '2026-08-03..2026-08-21' in str(failure.value)
    finally:
        current.reset(token)


@pytest.mark.parametrize(('window', 'expected_hours'), [
    (None, {(4, 0), (19, 55)}),
    ('regular', {(4, 0), (19, 55)}),
    ('daytime', {(4, 0), (19, 55), (20, 0)}),
])
def test_d528_provider_gaps_admit_daytime_labels_only_for_the_daytime_order_window(tmp_path, window, expected_hours):
    """Gap diagnostics use the same D528 admission as the LEAN input line."""
    from lean_backend.equity_data import execution_order_window
    day, _, timestamps, request = _us_5m_state(tmp_path)
    token = execution_order_window.set(window)
    try:
        gap = GapInput(tmp_path, request)
        gap.observe_prepared('us', 'AAPL', '5m', [], [], minutes=5)
    finally:
        execution_order_window.reset(token)
    assert {entry['bucket'] for entry in gap.result()['items']} == {timestamps[hour] for hour in expected_hours}
