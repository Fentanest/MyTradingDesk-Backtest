#!/usr/bin/env python3
"""Offline shared P1/P2 vectors; regenerate after an approved converter change."""
import datetime as dt
import json
from pathlib import Path
import tempfile
from test_market_calendar_import import m, row, scope, publication, KST

OUT = m.CONTRACT_DIR / 'fixtures/market-calendar/import-reader-v1.json'
NOW = dt.datetime(2026, 10, 18, 12, tzinfo=dt.timezone.utc)

def generate():
    rows = []
    for day in range(12, 19):
        for venue in ('krx', 'nxt', 'nyse', 'nasdaq'):
            rows.append(row(f'202610{day}', venue, 'closed' if day >= 17 else 'open'))
    rows += [row('20260102', 'krx', sessions=[
        {'code':'opening_auction','start':'09:30:00','end':'10:00:00','tz':KST},
        {'code':'regular','start':'10:00:00','end':'15:30:00','tz':KST},
        {'code':'closing_auction','start':'15:20:00','end':'15:30:00','tz':KST}]),
        row('20260102','nxt',sessions=[
        {'code':'main','start':'10:00:30','end':'15:20:00','tz':KST},
        {'code':'after','start':'15:40:00','end':'20:00:00','tz':KST}]),
        row('20260911','krx'), row('20260914','krx')]
    for venue in ('nyse','nasdaq'):
        r=row('20261127',venue); r['sessions'][0]['end']='13:00:00';rows.append(r)
    with tempfile.TemporaryDirectory() as tmp:
        state=m.fetch(tmp,publication({2026:rows,2027:[row('20270105','nyse')],
            2028:[row('20280105','nyse')],2029:[row('20290105','nyse')]},
            [scope(v,2026) for v in ('krx','nxt','nyse','nasdaq')]+[
                scope('nyse',2027),scope('nasdaq',2027,validity='held',included=False,reason='nasdaq-2027-annual',
                    unpublished=True,unpublished_evidence=[{'source_id':'nasdaq-2027-annual',
                        'fetched_at':NOW.isoformat(),'raw_sha256':'a'*64,'rule':'annual_not_published'}]),
                scope('nyse',2028),scope('nasdaq',2028,validity='held',included=False,
                    reason='nasdaq-2028-annual; annual publication pending',unpublished=True,
                    unpublished_evidence=[{'source_id':'nasdaq-2028-annual','fetched_at':NOW.isoformat(),
                        'raw_sha256':'b'*64,'rule':'annual_not_published'}]),
                scope('nyse',2029),scope('nasdaq',2029,validity='held',included=False,reason='nasdaq-2029-annual')]),now=NOW)
        manifest,files=m.load_bundle(tmp,state)
        entries=m.convert_bundle(manifest,files,state,NOW,m.Contracts())
        by_date={e['date']:e for e in entries if e['market']=='us'}
        assert by_date['20280105']['state']=='confirmed_open' and by_date['20280105']['us_source']==['nyse']
        assert by_date['20290105']['state']=='unverified'
        bundle=Path(tmp)/'bundles'/state['current']['bundle']
        return {'now':NOW.isoformat(),'files':{str(p.relative_to(tmp)):p.read_text() for p in sorted(Path(tmp).rglob('*.json'))},'entries':entries}

if __name__=='__main__':
    OUT.write_text(json.dumps(generate(),ensure_ascii=False,sort_keys=True,indent=1)+'\n')
