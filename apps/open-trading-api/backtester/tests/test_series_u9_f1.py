"""Sol independent.py B3: same 2020 monthly proof and 2017..2022 request."""
import hashlib
import json
from datetime import UTC, date, datetime
from types import SimpleNamespace

import pytest
from lean_backend.auxiliary import prepare
from kis_backtest.codegen.generator import LeanCodeGenerator
from lean_backend.historical_store import HistoricalCandleStore


@pytest.mark.asyncio
async def test_u9_f1_unreceived_requested_years_are_not_a_rejection(tmp_path):
    rows=[dict(ts=int(datetime(2020,m,1,tzinfo=UTC).timestamp()),ohlcv=[10.+m,30.+m,5.,20.+m,float(m)],source='ls',price_basis='adjusted',proof_id='a'*64) for m in range(1,13)]
    # Independent immutable local proof; deliberately no requested years 2017-19 or 2021-22.
    path=tmp_path/'candle-store/index/us/M/SPI@SPX.csv';path.parent.mkdir(parents=True)
    (tmp_path/'shared/market-calendar').mkdir(parents=True);(tmp_path/'shared/market-calendar/market-ledger.json').write_text('fixture')
    contents=[','.join(map(str,[r['ts'],*r['ohlcv'],r['source'],r['price_basis']])) for r in rows]
    raw=b'{}';raw_hash=hashlib.sha256(raw).hexdigest();raw_ref=f'candle-ingestion/provider-raw/{raw_hash}.json'
    (tmp_path/raw_ref).parent.mkdir(parents=True);(tmp_path/raw_ref).write_bytes(raw)
    proof=dict(coordinate=path.relative_to(tmp_path).as_posix(),source='ls',price_basis='adjusted',row_content_hashes=[hashlib.sha256(c.encode()).hexdigest() for c in contents],provider_proofs=[dict(provider='ls',endpoint_tr='t3518',http_status=200,response_at='2021-01-02T00:00:00Z',rows_quarantined=0,partial_resume_cursor='',end_proof={'kind':'short_page','rows':12,'requested':100},response_hash=raw_hash,raw_response_ref=raw_ref)])
    payload=json.dumps(proof,sort_keys=True,separators=(',',':')).encode();pid=hashlib.sha256(payload).hexdigest();p=tmp_path/'candle-ingestion/row-proofs'/f'{pid}.json';p.parent.mkdir(parents=True);p.write_bytes(payload)
    path.write_text('\n'.join(c+','+pid+','+hashlib.sha256((hashlib.sha256(c.encode()).hexdigest()+pid).encode()).hexdigest() for c in contents))

    store = HistoricalCandleStore(tmp_path, 'http://unused')
    before = path.read_bytes()
    # Years not received (2017-19, 2021-22) are not a rejection: the received year is used.
    fetched = await store.fetch_index(market='us', symbol='spx', timeframe='1y',
                                      start_date=date(2017,1,1), end_date=date(2022,12,31))
    assert [bar.time.year for bar in fetched] == [2020]
    workspace = SimpleNamespace(data_dir=tmp_path/'workspace')
    await prepare(store, workspace, ['005930'], [('spx','1y')], '1d', date(2017,1,1), date(2022,12,31))
    lines = (workspace.data_dir/'auxiliary'/LeanCodeGenerator._series_key('spx','1y')/'005930.csv').read_text().splitlines()
    assert [line.split(',')[0] for line in lines] == ['20201231 00:00:00']
    assert path.read_bytes() == before
    assert not (tmp_path/'candle-store/index/us/Y').exists()
