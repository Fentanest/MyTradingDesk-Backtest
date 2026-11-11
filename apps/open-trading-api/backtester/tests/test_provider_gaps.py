"""Shared offline B2 (a)/(b); core calendar is mocked, no broker/runtime calls."""
import json
from datetime import UTC, date, datetime
from pathlib import Path
from types import SimpleNamespace

import httpx
import pytest
from kis_backtest.models.market_data import Bar
from lean_backend.historical_store import CandleStoreRangeError, HistoricalCandleStore
from lean_backend.provider_gaps import GapInput, current
from lean_backend.service import resample_daily_bars, write_equity_csv

FIXTURE = json.loads((Path(__file__).parents[4] / 'tests/fixtures/provider-gaps.json').read_text())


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
    import copy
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
