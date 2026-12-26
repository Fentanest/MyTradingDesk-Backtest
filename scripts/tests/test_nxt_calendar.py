"""N1 durable transport/proof regressions, offline in all timezone matrix lanes.

N14-A covers wire field drift and legacy candidate replay at the publisher's
entry point. Its final atomic write is mocked: tests never publish a cutover.
"""
import copy
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import nxt_calendar as c

FIXTURES=Path(__file__).resolve().parents[2]/'apps/open-trading-api/contracts/fixtures/nxt-calendar'
CONTRACT=FIXTURES.parents[1]/'candle-slot-contract.json'
CUTOVER=Path(__file__).resolve().parents[1]/'nxt-calendar-cutover.py'
DUPLICATES=Path(__file__).resolve().parent/'fixtures/nxt-calendar-duplicates.json'

class NxtCalendarTest(unittest.TestCase):
    def test_cal0a_weekend_union_is_exact_and_never_promotes_weekdays(self):
        entry={'market':'kr','venue':'nxt','date':'20260905','state':'confirmed_closed',
               'basis':'confirmed','source':'nxt:calendar',
               'proof':c.proof('nxt_saturday_rule',['a'*64],'b'*64,'last_page_empty')}
        material='calendar-rule:weekend|v1|kr|nxt|Asia/Seoul|20250304|20261231|20260905'
        fields=['provider_record_refs','raw_response_refs','request_hashes','response_hashes',
                'end_proofs','source_refs','source_row_hashes']
        proof={'proof_id':'','kind':'calendar_evidence_agreement'}
        for field in fields:
            extra=[material] if field=='source_refs' else [c.digest(material.encode())] if field=='source_row_hashes' else []
            proof[field]=sorted(set(entry['proof'][field]+extra))
        proof['proof_id']=c.digest(json.dumps(proof,separators=(',',':')).encode())
        canonical=dict(entry,source='calendar-rule:weekend',proof=proof)
        c.verify_projection({'entries':[entry]},{'schema_version':2,'entries':[canonical]},'20260905')
        for field,value in [('proof_id','bad'),('kind','calendar_evidence_conflict'),('source_refs',[]),('end_proofs',[])]:
            bad=copy.deepcopy(canonical);bad['proof'][field]=value
            self.assertFalse(c.weekend_agreement(entry,bad),field)
        for field,value in [('date','20260907'),('venue','krx'),('state','confirmed_open')]:
            bad=dict(canonical,**{field:value})
            self.assertFalse(c.weekend_agreement(entry,bad),field)

    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.root=Path(self.temp.name)
    def tearDown(self):self.temp.cleanup()
    def walk(self,payloads):
        it=iter(payloads)
        def fetch(url,body):
            p=next(it)
            if isinstance(p,Exception):raise p
            return json.dumps(p).encode(),p
        return c.walk(self.root,'https://www.nextrade.co.kr/dailyInfo/dailyInfoList.do',fetch,2,lambda:None,'20250304','20250307')
    def test_empty_terminal_raw_replays(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}]},{'dailyInfoList':[]}])
        self.assertEqual(m['end_proof']['kind'],'last_page_empty')
        self.assertEqual(c.replay(self.root,m),{'20250304':m['pages'][0]['response_hash']})
        self.assertEqual(json.loads(c.read_raw(self.root,m['end_proof']['evidence_response_hash'])),{'dailyInfoList':[]})
    def test_exact_cursor_terminal_and_tampered_counts(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}],'page':1,'total':1,'records':1}])
        self.assertEqual(m['end_proof']['kind'],'cursor_exhausted')
        self.assertFalse(c.exhausted({'page':1,'total':1,'records':2},1,1))
        self.assertFalse(c.exhausted({'page':1,'total':1},1,1))
        self.assertFalse(c.exhausted({'page':'1','total':1,'records':1},1,1))
    def test_missing_schema_never_empty(self):
        with self.assertRaises(RuntimeError):self.walk([{}])
        self.assertFalse((self.root/'calendar-proofs').exists())
        self.assertEqual(len(list((self.root/'calendar-raw').glob('*'))),1)
    def test_duplicate_stalled_walk_fails(self):
        p={'dailyInfoList':[{'aggDd':'20250304'}]}
        with self.assertRaises(RuntimeError):self.walk([p,p])
        self.assertFalse((self.root/'calendar-proofs').exists())
    def duplicate_manifest(self,payloads):
        # Preserve correctly hashed raw/requests so replay reaches date checks.
        pages=[]
        for index,payload in enumerate(payloads,1):
            body={'pageIndex':index,'pageUnit':5,'scBeginDe':'20260911','scEndDe':'20261002'}
            pages.append({'page_index':index,'request':body,
                          'request_hash':c.digest(c.encode({'url':'offline','body':body})),
                          'response_hash':c.save_raw(self.root,json.dumps(payload).encode()),
                          'row_count':len(payload['dailyInfoList'])})
        manifest={'requested_range':{'start':'20260911','end':'20261002'},'pages':pages,
                  'end_proof':{'kind':'last_page_empty','evidence_response_hash':pages[-1]['response_hash']},
                  'source_url':'offline','collected_at':'2026-10-03T00:00:00+00:00'}
        manifest['walk_id']=c.digest(c.encode(manifest))
        return manifest
    def test_zero_trade_duplicate_rows_are_one_date_and_raw_is_preserved(self):
        rows=json.loads(DUPLICATES.read_bytes())
        # Both empty-before-normal and normal-before-empty occur in one page.
        payload={'dailyInfoList':[rows[3],rows[2],rows[0],rows[1],rows[4]],
                 'page':1,'total':1,'records':5}
        raw=json.dumps(payload).encode()
        manifest=c.walk(self.root,'offline',lambda *_:(raw,payload),5,lambda:None,'20260911','20261002')
        self.assertEqual(manifest['end_proof']['kind'],'cursor_exhausted')
        self.assertEqual(manifest['pages'][0]['row_count'],5)
        response_hash=c.digest(raw)
        self.assertEqual(c.read_raw(self.root,response_hash),raw)
        self.assertEqual(c.replay(self.root,manifest),dict.fromkeys(['20260911','20260914','20261002'],response_hash))
    def test_nonzero_duplicate_rows_fail_walk_and_replay(self):
        row=json.loads(DUPLICATES.read_bytes())[0]
        different=dict(row,totalAccTdQty=row['totalAccTdQty']+1)
        payload={'dailyInfoList':[row,different]}
        with self.assertRaisesRegex(RuntimeError,'duplicate calendar date'):
            self.walk([payload])
        self.assertFalse((self.root/'calendar-proofs').exists())
        manifest=self.duplicate_manifest([payload,{'dailyInfoList':[]}])
        with self.assertRaisesRegex(RuntimeError,'duplicate calendar date'):
            c.replay(self.root,manifest)
    def test_only_zero_trade_duplicate_rows_fail_walk_and_replay(self):
        row=json.loads(DUPLICATES.read_bytes())[3]
        payload={'dailyInfoList':[row,dict(row,registDt=row['registDt']+1)],
                 'page':1,'total':1,'records':2}
        with self.assertRaisesRegex(RuntimeError,'duplicate calendar date'):
            self.walk([payload])
        self.assertFalse((self.root/'calendar-proofs').exists())
        manifest=self.duplicate_manifest([payload,{'dailyInfoList':[]}])
        with self.assertRaisesRegex(RuntimeError,'duplicate calendar date'):
            c.replay(self.root,manifest)
    def test_page_overlap_still_fails_after_zero_trade_deduplication(self):
        rows=json.loads(DUPLICATES.read_bytes())[:2]
        first={'dailyInfoList':rows}
        second={'dailyInfoList':[dict(rows[0],registDt=rows[0]['registDt']+1)]}
        with self.assertRaisesRegex(RuntimeError,'duplicate/stalled'):
            self.walk([first,second])
        self.assertFalse((self.root/'calendar-proofs').exists())
        manifest=self.duplicate_manifest([first,second,{'dailyInfoList':[]}])
        self.assertNotEqual(manifest['pages'][0]['response_hash'],manifest['pages'][1]['response_hash'])
        with self.assertRaisesRegex(RuntimeError,'duplicate calendar date'):
            c.replay(self.root,manifest)
    def test_interruption_retry_and_request_evolution(self):
        p={'dailyInfoList':[{'aggDd':'20250304'}]}
        with self.assertRaises(OSError):self.walk([p,OSError('crash')])
        self.assertFalse((self.root/'calendar-proofs').exists())
        m=self.walk([p,{'dailyInfoList':[]}])
        n=self.walk([{'dailyInfoList':[{'aggDd':'20250305'}]},{'dailyInfoList':[]}])
        self.assertEqual(m['pages'][0]['request_hash'],n['pages'][0]['request_hash'])
        self.assertNotEqual(m['pages'][0]['response_hash'],n['pages'][0]['response_hash'])
        c.replay(self.root,m);c.replay(self.root,n)
    def test_collision_and_corrupt_raw_fail(self):
        h=c.save_raw(self.root,b'first');c.save_raw(self.root,b'first')
        path=self.root/'calendar-raw'/f'{h}.json';path.write_bytes(b'corrupt')
        with self.assertRaises(RuntimeError):c.save_raw(self.root,b'first')
        with self.assertRaises(RuntimeError):c.read_raw(self.root,h)
    def test_manifest_identity_tampering(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}]},{'dailyInfoList':[]}])
        m['requested_range']['end']='20250308'
        with self.assertRaises(RuntimeError):c.replay(self.root,m)
    def evidence(self):
        for p in (FIXTURES/'calendar-raw').glob('*'):c.save_raw(self.root,p.read_bytes())
        return json.loads((FIXTURES/'calendar-evidence.json').read_bytes())
    def test_four_promotion_cases_and_all_three_real_exceptions(self):
        e=self.evidence()
        self.assertEqual(c.classify('20250505',None,e,self.root)[:2],('confirmed_closed','nxt_holiday_rule'))
        self.assertEqual(c.classify('20250501',None,e,self.root)[:2],('confirmed_closed','nxt_closure_notice'))
        self.assertEqual(c.classify('20250310',None,e,self.root)[0],'unverified')
        for day in ['20250304','20251113','20260102']:
            state,kind,hashes,windows=c.classify(day,None,e,self.root)
            self.assertEqual((state,kind),('confirmed_open','nxt_boundary_notice'))
            self.assertEqual([w['window_code'] for w in windows],['main','after_execution'])
            self.assertTrue(hashes)
        # Both parts of the holiday expression are necessary.
        e.pop('rule_versions')
        self.assertEqual(c.classify('20250505',None,e,self.root)[0],'unverified')
    def test_rule_effective_dates_saturday_and_labor_day(self):
        e=self.evidence()
        self.assertEqual(c.classify('20250308',None,e,self.root)[:2],('confirmed_closed','nxt_saturday_rule'))
        self.assertEqual(c.classify('20260501',None,e,self.root)[:2],('confirmed_closed','nxt_labour_day_rule'))
        self.assertTrue(c.rule_for('20260913',e,self.root)['labor_day'])
        self.assertFalse(c.rule_for('20260914',e,self.root)['labor_day'])
        # May 1 2028 is a Monday: the repealed clause cannot silently close it.
        self.assertEqual(c.classify('20280501',None,e,self.root)[0],'unverified')
        self.assertEqual(c.classify('20251231',None,dict(e,notices=[]),self.root)[:2],('confirmed_closed','nxt_year_end_rule'))

    def test_open_closed_conflict_is_not_positive_wins(self):
        e=self.evidence()
        with self.assertRaises(RuntimeError):c.classify('20250501','a'*64,e,self.root)
    def test_rule_ranges_and_raw_cannot_silently_select_wrong_edition(self):
        e=self.evidence()
        e['rule_versions'][0]['effective_end']='20260914'
        with self.assertRaisesRegex(RuntimeError,'overlapping'):
            c.rule_for('20250308',e,self.root)
        e=self.evidence()
        e['rule_versions'][0]['labor_day']='true'
        with self.assertRaisesRegex(RuntimeError,'unreviewed'):
            c.classify('20260501',None,e,self.root)
        e=self.evidence()
        e['rule_versions'][0]['response_hash']=c.save_raw(self.root,b'not a regulation PDF')
        with self.assertRaisesRegex(RuntimeError,'not a PDF'):
            c.classify('20260501',None,e,self.root)
        e=self.evidence()
        e.pop('rule_versions')
        e['rule_response_hash']='98c3c7af7f05bdd5f731e98875495e9945e044e7a2b3493a907f95f2834bff5f'
        self.assertEqual(c.classify('20260501',None,e,self.root)[0],'unverified')
    def test_article_four_nine_offline_cases(self):
        e=self.evidence()
        # Remove notices to exercise the regulation itself, especially item 2.
        e['notices']=[]
        cases=[
            ('20250308','confirmed_closed','nxt_saturday_rule'),
            ('20260912','confirmed_closed','nxt_saturday_rule'),
            ('20260919','confirmed_closed','nxt_saturday_rule'),
            ('20250505','confirmed_closed','nxt_holiday_rule'),
            ('20260501','confirmed_closed','nxt_labour_day_rule'),
            ('20290501','unverified','nxt_absence_unverified'),
            ('20251231','confirmed_closed','nxt_year_end_rule'),
            ('20261231','confirmed_closed','nxt_year_end_rule'),
            ('20250310','unverified','nxt_absence_unverified'),
        ]
        for day,state,kind in cases:
            with self.subTest(day=day):
                result=c.classify(day,None,e,self.root)
                self.assertEqual(result[:2],(state,kind))
                if state=='confirmed_closed':
                    self.assertIn(c.rule_for(day,e,self.root)['response_hash'],result[2])
        # No PDF, no promotion; the old PDF cannot authorize a post-repeal date.
        e['rule_versions'] = e['rule_versions'][:1]
        self.assertEqual(c.classify('20260919',None,e,self.root)[0],'unverified')
        e.pop('rule_versions')
        self.assertEqual(c.classify('20250308',None,e,self.root)[0],'unverified')
    def test_repealed_labour_day_and_shifted_year_end_require_dated_notice(self):
        e=self.evidence()
        # Synthetic dates with authentic raw exercise only the reviewed-evidence
        # interface; they are never published as actual official notices.
        notice=copy.deepcopy(e['notices'][0])
        for day in ['20290501','20271230']:
            self.assertEqual(c.classify(day,None,e,self.root)[0],'unverified')
            notice['date']=day
            e['notices']=[notice]
            self.assertEqual(c.classify(day,None,e,self.root)[:2],('confirmed_closed','nxt_closure_notice'))
    def test_boundary_proof_pairing_and_determinism(self):
        b=json.loads((FIXTURES/'boundary-fixtures.json').read_bytes())[0]['boundary_overrides']
        p=[('b','1'*64),('a','2'*64)]
        id=c.boundary_id('kr','nxt','20250304',b,p)
        self.assertEqual(id,c.boundary_id('kr','nxt','20250304',b,list(reversed(p))))
        self.assertNotEqual(id,c.boundary_id('kr','nxt','20250304',b,[('a','1'*64),('b','2'*64)]))
        b=copy.deepcopy(b);b['windows'][0]['start']='10:01:00'
        self.assertNotEqual(id,c.boundary_id('kr','nxt','20250304',b,p))
    def test_cutover_requires_every_date_proof_and_both_readers(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':d} for d in ['20250304','20250305','20250306','20250307']]},{'dailyInfoList':[]}])
        r=c.candidate(self.root,m,{},CONTRACT)
        current,write,reads=c.boundary_proof_revisions(CONTRACT)
        ready={'status':'healthy','reader_revision':'fixture-revision','market_ledger_read_versions':[1,2],'provider_cache_read_versions':[1,2],
               'candle_slot_contract_sha256':current,'boundary_proof_write_sha256':write,
               'boundary_proof_read_sha256':reads}
        payload=c.cutover_payload(r,m,ready,ready,'20250307')
        self.assertEqual(payload['watermark'],'20250307')
        self.assertEqual(payload['schema_version'],3)
        self.assertEqual(payload['candle_slot_contract_sha256'],current)
        self.assertIn(current,reads)
        wrong=copy.deepcopy(r);wrong['walk_ids']=['0'*64]
        with self.assertRaisesRegex(RuntimeError,'identity'):
            c.cutover_payload(wrong,m,ready,ready,'20250307')
        ledger={'schema_version':2,'entries':copy.deepcopy(r['entries'])}
        c.verify_projection(r,ledger,'20250307')
        v3=dict(ledger,schema_version=3,writer_revision='n14-holiday-observation-writer-v1')
        c.verify_projection(r,v3,'20250307')
        with self.assertRaisesRegex(RuntimeError,'writer revision'):
            c.verify_projection(r,dict(v3,writer_revision=''),'20250307')
        official=copy.deepcopy(v3)
        official['entries'][0]['proof']['official']={'entry':{}}
        with self.assertRaisesRegex(RuntimeError,'official cutover'):
            c.verify_projection({'entries':official['entries']},official,'20250307')
        ledger['entries'][0]['state']='unverified'
        with self.assertRaisesRegex(RuntimeError,'differs'):
            c.verify_projection(r,ledger,'20250307')
        for field,value in [('status','unhealthy'),('reader_revision','other'),('market_ledger_read_versions',[1])]:
            bad=dict(ready);bad[field]=value
            with self.assertRaises(RuntimeError):c.cutover_payload(r,m,ready,bad,'20250307')
        bad=dict(ready);bad['boundary_proof_read_sha256']=[current]
        with self.assertRaisesRegex(RuntimeError,'reader mismatch'):
            c.cutover_payload(r,m,ready,bad,'20250307')
        r['entries'][1]['state']='unverified'
        with self.assertRaises(RuntimeError):c.cutover_payload(r,m,ready,ready,'20250307')
        self.assertFalse((self.root/'nxt-cutover.json').exists())

    def test_candidate_basis_covers_confirmed_closed_and_unverified(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250305'}]},{'dailyInfoList':[]}])
        evidence=self.evidence()
        notice=copy.deepcopy(next(n for n in evidence['notices'] if n['kind']=='closed'))
        notice['date']='20250306'
        evidence['notices'].append(notice)
        result=c.candidate(self.root,m,evidence,CONTRACT,persist=False)
        self.assertEqual([(e['state'],e['basis']) for e in result['entries']], [
            ('confirmed_open','confirmed'),('confirmed_open','confirmed'),
            ('confirmed_closed','confirmed'),('unverified','unverified')])
        self.assertIn('boundary_overrides',result['entries'][0])
        self.assertEqual(result['entries'][0]['boundary_overrides']['candle_slot_contract_sha256'],
                         c.boundary_proof_revisions(CONTRACT)[1])
        self.assertNotIn('boundary_overrides',result['entries'][1])
        for state in ['unknown','confirmed_future','rule_projected_unknown']:
            with self.assertRaises(KeyError):c.calendar_basis(state)

    def test_projection_reports_unknown_and_missing_fields_on_either_side(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}]},{'dailyInfoList':[]}])
        original=c.candidate(self.root,m,{},CONTRACT,persist=False)
        for owner in ['candidate','canonical','both']:
            for missing in [True,False]:
                with self.subTest(owner=owner,missing=missing):
                    result=copy.deepcopy(original)
                    ledger={'schema_version':2,'entries':copy.deepcopy(original['entries'])}
                    rows=[]
                    if owner in ['candidate','both']:rows.append(result['entries'][0])
                    if owner in ['canonical','both']:rows.append(ledger['entries'][0])
                    for row in rows:
                        if missing:row.pop('basis')
                        else:row['future_evidence']={'kind':'new'}
                    with self.assertRaisesRegex(RuntimeError,
                            "date=20250304 owner=.*missing_keys=\\['basis'\\]" if missing
                            else "date=20250304 owner=.*unknown_keys=\\['future_evidence'\\]"):
                        c.verify_projection(result,ledger,'20250307')

    def test_projection_reports_value_and_sparse_boundary_differences(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}]},{'dailyInfoList':[]}])
        result=c.candidate(self.root,m,self.evidence(),CONTRACT,persist=False)
        for key,value in [('state','unverified'),('basis','unverified'),('proof',{}),
                          ('source','other'),('boundary_overrides',None)]:
            with self.subTest(key=key):
                ledger={'schema_version':2,'entries':copy.deepcopy(result['entries'])}
                ledger['entries'][0][key]=value
                with self.assertRaisesRegex(RuntimeError,f"date=20250304 differing_keys=\\['{key}'\\]"):
                    c.verify_projection(result,ledger,'20250307')
        ledger={'schema_version':2,'entries':copy.deepcopy(result['entries'])}
        ledger['entries'][0].pop('boundary_overrides')
        with self.assertRaisesRegex(RuntimeError,'differing_keys=.*boundary_overrides'):
            c.verify_projection(result,ledger,'20250307')

    def test_projection_missing_duplicate_and_watermark_scope(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':'20250304'}]},{'dailyInfoList':[]}])
        result=c.candidate(self.root,m,{},CONTRACT,persist=False)
        ledger={'schema_version':2,'entries':copy.deepcopy(result['entries'])}
        ledger['entries'][1]['future_evidence']=True
        ledger['entries'][1]['proof']['official']={'entry':{}}
        c.verify_projection(result,ledger,'20250304')
        ledger['entries'].pop(0)
        with self.assertRaisesRegex(RuntimeError,'date=20250304 missing canonical entry'):
            c.verify_projection(result,ledger,'20250304')
        ledger['entries']=[result['entries'][0]]*2
        with self.assertRaisesRegex(RuntimeError,'duplicate canonical NXT date'):
            c.verify_projection(result,ledger,'20250304')

    def cutover_fixture(self):
        m=self.walk([{'dailyInfoList':[{'aggDd':d} for d in ['20250304','20250305','20250306','20250307']]},{'dailyInfoList':[]}])
        result=c.candidate(self.root,m,{},CONTRACT,persist=False)
        # Use a nested fixture data root, preserving the walk's relative refs.
        data=self.root/'fixture-data'
        archive=data/'nxt-archiver'
        archive.mkdir(parents=True)
        (self.root/'calendar-proofs').rename(archive/'calendar-proofs')
        (self.root/'calendar-raw').rename(archive/'calendar-raw')
        c.atomic(archive/'calendar-evidence.json',c.encode({}))
        candidate_path=archive/'calendar-candidate.json'
        c.atomic(candidate_path,c.encode(result))
        ledger_path=data/'shared/market-calendar/market-ledger.json'
        c.atomic(ledger_path,c.encode({'schema_version':2,'entries':result['entries']}))
        current,write,reads=c.boundary_proof_revisions(CONTRACT)
        ready={'status':'healthy','calendar_reader':{'status':'healthy','reader_revision':'fixture-revision',
               'market_ledger_read_versions':[1,2],'provider_cache_read_versions':[1,2],
               'candle_slot_contract_sha256':current,'boundary_proof_write_sha256':write,
               'boundary_proof_read_sha256':reads}}
        readiness=self.root/'ready.json'
        c.atomic(readiness,c.encode(ready))
        argv=[str(CUTOVER),'--data-root',str(data),'--rust-readiness',str(readiness),
              '--go-readiness',str(readiness),'--watermark','20250307','--contract',str(CONTRACT),'--write']
        return result,candidate_path,ledger_path,argv

    def test_cutover_entrypoint_accepts_legacy_and_current_before_mocked_write(self):
        result,candidate_path,ledger_path,argv=self.cutover_fixture()
        for legacy in [True,False]:
            with self.subTest(legacy=legacy):
                stored=copy.deepcopy(result)
                if legacy:
                    for entry in stored['entries']:entry.pop('basis')
                candidate_path.write_bytes(c.encode(stored))
                before=candidate_path.read_bytes(),ledger_path.read_bytes()
                with patch.object(sys,'argv',argv),patch.object(c,'atomic') as publish,redirect_stdout(io.StringIO()) as out:
                    runpy.run_path(str(CUTOVER),run_name='__main__')
                publish.assert_called_once()
                self.assertEqual(publish.call_args.args[0],ledger_path.with_name('nxt-cutover.json'))
                self.assertEqual(json.loads(publish.call_args.args[1])['watermark'],'20250307')
                self.assertTrue(json.loads(out.getvalue())['written'])
                self.assertEqual(before,(candidate_path.read_bytes(),ledger_path.read_bytes()))
                self.assertFalse(ledger_path.with_name('nxt-cutover.json').exists())

    def test_cutover_legacy_compatibility_does_not_hide_tampering(self):
        result,candidate_path,ledger_path,argv=self.cutover_fixture()
        for key,value in [('basis','unverified'),('basis',None),('proof',{}),
                          ('state','unverified'),('future_evidence',True)]:
            with self.subTest(key=key,value=value):
                stored=copy.deepcopy(result)
                for entry in stored['entries']:entry.pop('basis')
                stored['entries'][0][key]=value
                candidate_path.write_bytes(c.encode(stored))
                with patch.object(sys,'argv',argv),patch.object(c,'atomic') as publish:
                    with self.assertRaisesRegex(RuntimeError,'candidate differs from raw evidence replay'):
                        runpy.run_path(str(CUTOVER),run_name='__main__')
                publish.assert_not_called()
        candidate_path.write_bytes(c.encode(result))
        ledger=json.loads(ledger_path.read_bytes())
        ledger['entries'][0]['future_evidence']=True
        ledger_path.write_bytes(c.encode(ledger))
        with patch.object(sys,'argv',argv),patch.object(c,'atomic') as publish:
            with self.assertRaisesRegex(RuntimeError,'unknown_keys=.*future_evidence'):
                runpy.run_path(str(CUTOVER),run_name='__main__')
        publish.assert_not_called()
        self.assertFalse(ledger_path.with_name('nxt-cutover.json').exists())


class RuleProjectionTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        for source in (FIXTURES / 'calendar-raw').glob('*.json'):
            c.save_raw(self.root, source.read_bytes())
        self.evidence = json.loads((FIXTURES / 'calendar-evidence.json').read_bytes())
    def tearDown(self):
        self.temp.cleanup()
    def test_rule_projection_reads_official_binding_and_legacy_watermark(self):
        # Read-only snapshot of the 2026-10-16 operating schema-4 binding.
        official=json.loads((Path(__file__).parent/'fixtures/nxt-cutover-official.json').read_bytes())
        self.assertEqual((official['schema_version'],official['mode']),(4,'official'))
        self.assertNotIn('watermark',official)
        cutover=self.root/'shared/market-calendar/nxt-cutover.json'
        manifest={'walk_id':'a'*64,'requested_range':{'end':'20261015'}}
        for binding,cutoff,first in [(official,'20261015','20261016'),
                                     ({'schema_version':3,'watermark':'20261014'},'20261014','20261015')]:
            with self.subTest(schema=binding['schema_version']):
                c.atomic(cutover,c.encode(binding))
                result=c.publish_rule_projection(self.root,manifest,self.evidence,CONTRACT)
                self.assertEqual(result['confirmed_through'],cutoff)
                self.assertEqual(min(e['date'] for e in result['entries']),first)
                self.assertEqual({e['venue'] for e in result['entries']},{'nxt','krx'})
                self.assertTrue(all(e['basis'] in ('rule_projected','unverified') for e in result['entries']))
                self.assertEqual(json.loads((self.root/'calendar-rule-projection.json').read_bytes()),result)
                self.assertEqual(json.loads(cutover.read_bytes()),binding)
    def test_current_and_future_rule_basis_never_claims_confirmed(self):
        self.assertEqual(c.project_rule_day('20260907','nxt',self.evidence,self.root)[0], 'rule_projected_open')
        self.assertEqual(c.project_rule_day('20260906','nxt',self.evidence,self.root)[0], 'rule_projected_closed')
        self.assertEqual(c.project_rule_day('20260924','nxt',self.evidence,self.root)[0], 'rule_projected_closed')
        self.assertEqual(c.project_rule_day('20270104','nxt',self.evidence,self.root)[0], 'unverified')
        self.assertEqual(c.project_rule_day('20260907','krx',dict(self.evidence,krx={}),self.root)[0], 'unverified')
    def test_historical_absence_is_still_unknown(self):
        self.assertEqual(c.classify('20260907',None,self.evidence,self.root)[0], 'unverified')
    def test_special_open_preserves_missing_pre_and_effective_rule(self):
        state,hashes,windows=c.project_rule_day('20260102','nxt',self.evidence,self.root)
        self.assertEqual(state,'rule_projected_open')
        self.assertNotIn('pre',[w['window_code'] for w in windows])
        self.assertEqual(c.rule_for('20260913',self.evidence,self.root)['labor_day'],True)
        self.assertEqual(c.rule_for('20260914',self.evidence,self.root)['labor_day'],False)
        self.assertTrue(hashes)
    def test_missing_or_corrupted_rule_bytes_cannot_project_open(self):
        h=self.evidence['rule_versions'][0]['response_hash']
        (self.root/'calendar-raw'/f'{h}.json').write_bytes(b'corrupt')
        with self.assertRaises(RuntimeError): c.project_rule_day('20260907','nxt',self.evidence,self.root)
    def test_walk_promotes_disagreeing_projected_day_and_records_alarm(self):
        projected = c.publish_rule_projection(self.root, {'walk_id':'a'*64,'requested_range':{'end':'20260905'}}, self.evidence, CONTRACT)
        self.assertTrue(projected['entries'])
        payload={'dailyInfoList':[{'aggDd':'20260906'}],'page':1,'total':1,'records':1}
        manifest=c.walk(self.root,'https://www.nextrade.co.kr/dailyInfo/dailyInfoList.do',lambda *_:(json.dumps(payload).encode(),payload),2,lambda:None,'20260906','20260906')
        result=c.candidate(self.root,manifest,self.evidence,CONTRACT)
        self.assertEqual(result['entries'][0]['state'],'confirmed_open')
        self.assertTrue(list((self.root/'rule-mismatches').glob('*.json')))
    def test_new_notice_recomputes_without_overwriting_runtime_catalog(self):
        initial=c.projection_evidence(self.root,CONTRACT)
        initial['reviewed_at']='runtime-newer'
        c.atomic(self.root/'calendar-evidence.json',c.encode(initial))
        loaded=c.projection_evidence(self.root,CONTRACT)
        self.assertEqual(loaded['reviewed_at'],'runtime-newer')

    def test_incomplete_notice_replaces_live_projection_with_unverified_axis(self):
        self.evidence['notices'].append({'date':'20260907','kind':'closed','scNttNo':999,'url':'https://www.nextrade.co.kr/test','response_hashes':['f'*64]})
        result=c.publish_rule_projection(self.root,{'walk_id':'a'*64,'requested_range':{'end':'20260905'}},self.evidence,CONTRACT)
        row=next(e for e in result['entries'] if e['date']=='20260907' and e['venue']=='nxt')
        self.assertEqual(row['state'],'unverified')
        self.assertEqual(row['basis'],'unverified')
        self.assertIn('rule_evidence_unavailable',row['reason'])

    def test_coverage_absence_is_not_inferred_from_holiday_keys(self):
        self.evidence.pop('holiday_coverage')
        self.assertEqual(c.project_rule_day('20260907','nxt',self.evidence,self.root)[0],'unverified')

class KrxRuleProjectionTest(unittest.TestCase):
    setUp = RuleProjectionTest.setUp
    tearDown = RuleProjectionTest.tearDown
    def test_cross_language_fixture_replays_the_reviewed_raw(self):
        expected=json.loads((FIXTURES/'krx-rule-projection-fixture.json').read_bytes())
        manifest={'walk_id':'60d23ebac7bfdb87275a75ab8f1553427c317016dadcdeeacc66bb7e35357cbc','requested_range':{'end':'20260905'}}
        actual=c.publish_rule_projection(self.root,manifest,self.evidence,CONTRACT)
        actual['entries']=[e for e in actual['entries'] if e['date'] in ('20260906','20260907','20260924','20261231')]
        actual.pop('projection_revision')
        actual['projection_revision']=c.digest(c.encode(actual))
        self.assertEqual(actual,expected)

    def test_verified_2026_raw_exact_holidays_and_no_rule_backdating(self):
        import krx_calendar as k
        record=self.evidence['krx']['official_holidays']['2026']
        self.assertEqual(record['response_hash'],'89ccce131de8d0c4baa6a30d62b7d2e8e3bdc872c71a21d7d81d4b667330d384')
        raw=k.replay(self.root,record,k.HOLIDAY_URL,k.holiday_form('2026'))
        self.assertEqual(set(k.holidays(raw,'2026')),set('20260101 20260216 20260217 20260218 20260302 20260501 20260505 20260525 20260603 20260717 20260817 20260924 20260925 20261005 20261009 20261225 20261231'.split()))
        for day,state in [('20260906','closed'),('20260907','open'),('20260924','closed'),('20260925','closed'),('20260928','open'),('20261005','closed'),('20261231','closed')]:
            self.assertEqual(c.project_rule_day(day,'krx',self.evidence,self.root)[0],'rule_projected_'+state)
        for day in ['20260818','20270104']:
            self.assertEqual(c.project_rule_day(day,'krx',self.evidence,self.root)[0],'unverified')

    def test_every_missing_source_revokes_krx_only(self):
        for kind in ['annual','board','rule','government']:
            with self.subTest(kind=kind):
                evidence=copy.deepcopy(self.evidence)
                krx=evidence['krx']
                if kind=='annual':krx['official_holidays']['2026']={'error':'TimeoutError'}
                if kind=='board':krx['notice_monitor']={'error':'TimeoutError'}
                if kind=='rule':krx['rule_versions'][0]['editions'][0]['response_hash']='f'*64
                if kind=='government':evidence['holiday_coverage']=[]
                result=c.publish_rule_projection(self.root,{'walk_id':'a'*64,'requested_range':{'end':'20260905'}},evidence,CONTRACT)
                row=next(e for e in result['entries'] if e['date']=='20260907' and e['venue']=='krx') if result['entries'] else None
                self.assertTrue(row is None or row['state']=='unverified')
                if kind!='government':
                    self.assertEqual(next(e for e in result['entries'] if e['date']=='20260907' and e['venue']=='nxt')['state'],'rule_projected_open')

    def test_raw_schema_hash_and_request_tampering_are_rejected(self):
        import krx_calendar as k
        record=copy.deepcopy(self.evidence['krx']['official_holidays']['2026'])
        raw=c.read_raw(self.root,record['response_hash'])
        for payload in [{}, {'block1':[]}, {'block1':json.loads(raw)['block1']*2}]:
            with self.assertRaises(ValueError): k.holidays(json.dumps(payload).encode(),'2026')
        with self.assertRaises(ValueError): k.holidays(raw,'2027')
        record['response_hash']='f'*64
        with self.assertRaises(RuntimeError):k.replay(self.root,record,k.HOLIDAY_URL,k.holiday_form('2026'))
        record=self.evidence['krx']['official_holidays']['2026']
        with self.assertRaises(RuntimeError):k.replay(self.root,record,k.HOLIDAY_URL,k.holiday_form('2025'))
        with self.assertRaises(ValueError):k.article_five(b'<html>error</html>')
        with self.assertRaises(ValueError):k.Transport()('https://example.com/',{})

    def test_one_time_catalog_upgrade_preserves_notices_and_failed_refresh(self):
        old=copy.deepcopy(self.evidence)
        notice={'date':'20260908','kind':'closed','response_hashes':['a'*64]}
        old['krx']={'status':'unverified','rule_versions':[],'notices':[notice]}
        c.atomic(self.root/'calendar-evidence.json',c.encode(old))
        loaded=c.projection_evidence(self.root,CONTRACT)
        self.assertEqual(loaded['krx']['notices'],[notice])
        self.assertTrue(loaded['krx']['rule_versions'])
        loaded['krx']['official_holidays']['2026']={'error':'TimeoutError'}
        c.atomic(self.root/'calendar-evidence.json',c.encode(loaded))
        self.assertEqual(c.projection_evidence(self.root,CONTRACT)['krx']['official_holidays']['2026'],{'error':'TimeoutError'})

    def test_readonly_refresh_notice_alarm_no_clock_synthesis_and_recovery(self):
        import krx_calendar as k
        board=json.loads(c.read_raw(self.root,self.evidence['krx']['notice_monitor']['response_hash']))
        board['output']['OutBlock_1'][0]['TITLE']='2026년 매매거래시간 변경 안내'
        calls=[]
        def fetch(url,form):
            calls.append((url,form))
            if url==k.OTP_URL:return b'A'*(216 if len(calls)==1 else 172)
            if url==k.BOARD_URL:return json.dumps(board).encode()
            return c.read_raw(self.root,self.evidence['krx']['official_holidays'][form['search_bas_yy']]['response_hash'])
        result=k.refresh(self.root,copy.deepcopy(self.evidence),fetch)
        self.assertEqual(len(calls),7)
        self.assertEqual({url for url,_ in calls},{k.OTP_URL,k.HOLIDAY_URL,k.BOARD_URL})
        self.assertEqual(result['krx']['notices'],[])
        self.assertTrue(list((self.root/'rule-mismatches').glob('*.json')))
        self.assertEqual(c.project_rule_day('20260907','krx',result,self.root)[0],'rule_projected_open')
        def fail(url,form):raise TimeoutError('fixture')
        failed=k.refresh(self.root,result,fail)
        self.assertEqual(c.project_rule_day('20260907','krx',failed,self.root)[0],'unverified')
        recovered=k.refresh(self.root,failed,fetch)
        self.assertEqual(c.project_rule_day('20260907','krx',recovered,self.root)[0],'rule_projected_open')
        projected=c.publish_rule_projection(self.root,{'walk_id':'a'*64,'requested_range':{'end':'20260905'}},recovered,CONTRACT)
        entry=next(e for e in projected['entries'] if e['date']=='20260907' and e['venue']=='krx')
        self.assertEqual(len(entry['proof']['request_hashes']),4)
        self.assertNotIn('boundary_overrides',entry)


class OfficialCalendarTest(unittest.TestCase):
    def setUp(self):
        import official_calendar as official
        self.o = official
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.package = CONTRACT.parent/'fixtures/official-calendar'
        self.manifest = json.loads((self.package/'source-manifest.json').read_bytes())
        self.specs = {s['id']: s for s in self.manifest['assets']}
        self.generation = official.bootstrap(self.root, CONTRACT)
        self.now = official.datetime.fromisoformat(self.generation['catalog']['reviewed_at']) + official.timedelta(hours=2)

    def fetch(self, url, form=None):
        import krx_calendar as k
        if url == k.OTP_URL:
            return b'Z'*172  # Must never appear in any preserved raw.
        if url == k.HOLIDAY_URL:
            id = 'krx-annual-'+form['search_bas_yy']
            if id not in self.specs:
                return b'{"block1":[]}'
            return (self.package/self.specs[id]['path']).read_bytes()
        for spec in self.specs.values():
            request = spec['request']
            if url == request['url'] and (form or {}) == request['body']:
                return (self.package/spec['path']).read_bytes()
        raise ValueError('fixture source unpublished')

    def row(self, generation, venue, day):
        return next(e for e in generation['entries'] if (e['venue'],e['date']) == (venue,day))

    def test_official_nxt_historical_clock_scope_and_raw(self):
        for day in ['20250307','20250331','20261013']:
            self.assertTrue(self.o.decision(self.generation,'nxt',day,self.now)['schedule_admissible'])
        self.assertEqual(self.row(self.generation,'nxt','20250304')['windows'][0]['start'],'10:00:00')
        self.assertEqual(self.row(self.generation,'nxt','20250818')['reason'],'historical_time_edition_missing')
        self.assertFalse(self.o.decision(self.generation,'nxt','20250818',self.now)['schedule_admissible'])
        c.atomic(self.root/'official-calendar.json',c.encode(self.generation))
        h=self.generation['sources']['nxt-bylaw-amend-250325']['raw_sha256']
        (self.root/'calendar-raw'/(h+'.json')).unlink()
        replayed=self.o.bootstrap(self.root,CONTRACT)
        self.assertFalse(self.o.decision(replayed,'nxt','20250307',self.now)['schedule_admissible'])
        self.assertTrue(self.o.decision(replayed,'nxt','20250331',self.now)['schedule_admissible'])
        self.assertTrue(self.o.decision(replayed,'nxt','20261013',self.now)['schedule_admissible'])

    def test_official_bootstrap_parity_without_keys_or_walk(self):
        import os
        with patch.dict(os.environ, {}, clear=True), patch.object(c, 'walk', side_effect=AssertionError('walk forbidden')):
            self.o.validate(self.generation, self.root, CONTRACT)
            parity = json.loads((self.package/'parity.json').read_bytes())
            self.assertEqual(self.generation['generation_sha256'],parity['generation_sha256'])
            self.assertEqual(self.generation['generated_at'],parity['bootstrap_generated_at'])
            self.assertEqual(self.generation['catalog_sha256'],parity['catalog_sha256'])
            self.assertEqual(c.digest((self.package/'source-manifest.json').read_bytes()),parity['source_manifest_sha256'])
            for case in parity['cases']:
                row = self.row(self.generation, case['venue'], case['date'])
                expected = dict(case['expected'])
                if 'reason' not in expected:
                    # C2-F1's historical cases declare state/windows only.
                    # Still assert the reason, including unknown special clocks.
                    self.assertEqual(case['venue'], 'krx')
                    self.assertLess(case['date'], '20250101')
                    expected['reason'] = ('special_clock_source_missing'
                        if expected['state'].endswith('open') and not expected['windows']
                        else 'published_schedule')
                self.assertEqual({k:row[k] for k in ['state','windows','reason']}, expected)
            for case in parity['read_cases']:
                self.assertEqual(self.o.decision(self.generation,case['venue'],case['date'],self.o.datetime.fromisoformat(case['now'])),case['expected'])
            self.assertFalse((self.root/'calendar-candidate.json').exists())
        corrupt = copy.deepcopy(self.generation)
        corrupt['entries'][0]['state'] = 'confirmed_open'
        with self.assertRaises(ValueError):self.o.validate(corrupt,self.root,CONTRACT)
        raw = self.generation['sources']['krx-annual-2025']['raw_sha256']
        (self.root/'calendar-raw'/(raw+'.json')).write_bytes(b'corrupted')
        with self.assertRaises(RuntimeError):self.o.validate(self.generation,self.root,CONTRACT)
        # A corrupted KRX annual quarantines that year, preserving NXT.
        c.atomic(self.root/'official-calendar.json',c.encode(self.generation))
        isolated=self.o.bootstrap(self.root,CONTRACT)
        self.o.validate(isolated,self.root,CONTRACT)
        self.assertEqual(self.row(isolated,'nxt','20251013')['state'],'rule_projected_open')
        self.assertEqual(self.row(isolated,'krx','20251006')['state'],'unverified')

    def test_official_network_failure_last_good_and_read_time_age(self):
        good = self.o.refresh(self.root,CONTRACT,self.fetch,self.now)
        before = (self.root/'official-calendar.json').read_bytes()
        raws = {p.name:p.read_bytes() for p in (self.root/'calendar-raw').iterdir()}
        def timeout(*args):raise TimeoutError('isolated fixture')
        result = self.o.refresh(self.root,CONTRACT,timeout,self.now+self.o.timedelta(hours=49))
        self.assertEqual(before,(self.root/'official-calendar.json').read_bytes())
        self.assertEqual(good['generation_sha256'],result['generation_sha256'])
        self.assertEqual(raws,{p.name:p.read_bytes() for p in (self.root/'calendar-raw').iterdir()})
        day = (self.now.astimezone(c.KST)+self.o.timedelta(days=1)).strftime('%Y%m%d')
        self.assertTrue(self.o.decision(result,'nxt',day,self.now+self.o.timedelta(hours=23))['date_admissible'])
        status=json.loads((self.root/'official-calendar-status.json').read_bytes())
        for venue in ('nxt','krx'):
            result_day=self.o.decision(result,venue,day,self.now+self.o.timedelta(hours=49),status)
            self.assertTrue(result_day['date_admissible'])
            self.assertTrue(result_day['schedule_admissible'])
            self.assertTrue(result_day['stale'])
            self.assertTrue(result_day['degraded'])
            self.assertTrue(result_day['failures'])
            self.assertGreaterEqual(result_day['age_seconds'],49*3600)
            self.assertFalse(self.o.decision(result,venue,'20280103',self.now)['date_admissible'])
        self.assertTrue(self.o.decision(result,'nxt','20251013',self.now+self.o.timedelta(days=30))['date_admissible'])
        status=json.loads((self.root/'official-calendar-status.json').read_bytes())
        self.assertEqual(status['last_success'],self.now.isoformat())
        self.assertTrue(all(a['last_success']==self.now.isoformat() for id,a in status['sources'].items() if id in good['sources']))
        self.assertNotIn(b'Z'*172,b''.join(raws.values()))

    def test_official_bad_annual_and_unpublished_next_year_are_isolated(self):
        import krx_calendar as k
        original=self.generation['sources']['krx-annual-2026']['raw_sha256']
        def empty(url,form=None):
            if url==k.HOLIDAY_URL and form['search_bas_yy']=='2026':return b'{"block1":[]}'
            return self.fetch(url,form)
        result=self.o.refresh(self.root,CONTRACT,empty,self.now)
        self.assertEqual(self.row(result,'krx','20260924')['state'],'unverified')
        self.assertEqual(self.row(result,'krx','20251006')['state'],'confirmed_closed')
        self.assertEqual(self.row(result,'nxt','20251013')['state'],'rule_projected_open')
        self.assertEqual(result['sources']['krx-annual-2026']['raw_sha256'],original)
        with self.assertRaises(ValueError):k.holidays(c.read_raw(self.root,original),'2025')
        result=self.o.refresh(self.root,CONTRACT,self.fetch,self.o.datetime(2027,12,1,tzinfo=self.o.timezone.utc))
        self.assertEqual(self.row(result,'krx','20271231')['state'],'confirmed_closed')
        self.assertIn('krx-annual-2028',result['failures'])
        self.assertEqual(self.row(result,'krx','20260924')['state'],'confirmed_closed')

    def test_official_changed_notice_effective_boundary_and_conflict(self):
        spec=self.specs['nxt-notice-31']
        def changed(url,form=None):
            raw=self.fetch(url,form)
            return raw.replace(b'10:00:30',b'11:00:30') if url==spec['url'] else raw
        result=self.o.refresh(self.root,CONTRACT,changed,self.now)
        self.assertEqual(self.row(result,'nxt','20260102')['state'],'unverified')
        self.assertEqual(self.row(result,'nxt','20260101')['state'],'rule_projected_closed')
        self.assertEqual(self.row(result,'nxt','20260105')['state'],'rule_projected_open')
        # One source corpus with a duplicate incompatible explicit declaration.
        catalog=copy.deepcopy(self.generation['catalog'])
        notice=next(n for n in catalog['venues']['nxt']['notices'] if n['date']=='20260102')
        catalog['venues']['nxt']['notices'].append(dict(notice,state='confirmed_closed',windows=[]))
        row=self.o.entry_for('20260102','nxt',catalog,self.generation['sources'],{},self.root)
        self.assertEqual(row['reason'],'official_conflict')
        before=self.row(self.generation,'nxt','20260913')['proof']['rule_edition']
        after=self.row(self.generation,'nxt','20260914')['proof']['rule_edition']
        self.assertNotEqual(before,after)
        self.assertEqual(self.row(self.generation,'nxt','20261119')['windows'],[])
        clock_spec=self.specs['nxt-bylaw']
        def changed_clock(url,form=None):
            raw=self.fetch(url,form)
            return raw+b'\nchanged edition' if url==clock_spec['url'] else raw
        result=self.o.refresh(self.root,CONTRACT,changed_clock,self.now)
        row=self.row(result,'nxt','20261015')
        self.assertEqual(row['state'],'rule_projected_open')
        self.assertEqual(row['windows'],[])

    def test_official_observed_notice_change_survives_later_timeout(self):
        notices = self.o.collect_notices(self.fetch)
        ids = [id for id in notices if id.startswith('nxt-notice-')]
        self.assertLess(ids.index('nxt-notice-31'), ids.index('nxt-notice-2'))
        changed_url = self.specs['nxt-notice-31']['url']
        later_url = self.specs['nxt-notice-2']['url']
        events = []
        def fetch(url, form=None):
            if url == later_url:
                events.append('timeout')
                raise TimeoutError('isolated unrelated later notice')
            raw = self.fetch(url, form)
            if url == changed_url:
                self.assertIn(b'10:00:30', raw)
                raw = raw.replace(b'10:00:30', b'11:00:30')
                events.append(c.digest(self.o.public_bytes(raw)))
            return raw
        result = self.o.refresh(self.root, CONTRACT, fetch, self.now)
        self.assertEqual(len(events), 2)
        self.assertEqual(events[1], 'timeout')
        self.assertTrue((self.root/'calendar-raw'/(events[0]+'.json')).exists())
        self.o.validate(result, self.root, CONTRACT)
        self.assertEqual(self.row(result, 'nxt', '20260102')['state'], 'unverified')
        self.assertEqual(result['failures']['nxt-notice-31']['candidate_raw_sha256'], events[0])
        status = json.loads((self.root/'official-calendar-status.json').read_bytes())
        self.assertEqual(status['sources']['nxt-notices']['state'], 'transient')
        self.assertFalse(self.o.decision(result, 'nxt', '20260102', self.now, status)['schedule_admissible'])
        self.assertNotIn('nxt-notice-2', result['failures'])
        for venue in ('krx', 'nxt'):
            self.assertTrue(self.o.decision(result, venue, '20261015', self.now, status)['schedule_admissible'])

    def test_official_packaged_annual_must_match_rehashed_raw(self):
        spec = self.specs['kasi-annual-2025']
        raw = (self.package/spec['path']).read_bytes()
        self.assertIn('5월 6일'.encode(), raw)
        changed = raw.replace('5월 6일'.encode(), '5월 7일'.encode())
        parsed = self.o.kasi_year(changed, '2025')
        self.assertIn('20250507', parsed['holidays'])
        self.assertNotIn('20250506', parsed['holidays'])
        sources = copy.deepcopy(self.generation['sources'])
        previous = sources[spec['id']]
        sources[spec['id']] = self.o.source_record(self.root, spec, changed, previous['collected_at'])
        sources[spec['id']]['verified_at'] = previous['verified_at']
        catalog = copy.deepcopy(self.generation['catalog'])
        candidate = self.o.build(self.root, CONTRACT, catalog, sources, {}, self.generation['generated_at'])
        with self.assertRaisesRegex(ValueError, 'NXT annual extraction mismatch'):
            self.o.validate(candidate, self.root, CONTRACT)
        # The same parsed correction is valid when the catalog is bound to it.
        catalog['venues']['nxt']['annual']['2025']['holidays'] = parsed['holidays']
        candidate = self.o.build(self.root, CONTRACT, catalog, sources, {}, self.generation['generated_at'])
        self.o.validate(candidate, self.root, CONTRACT)
        self.assertEqual(self.row(candidate, 'nxt', '20250506')['state'], 'rule_projected_open')
        self.assertEqual(self.row(candidate, 'nxt', '20250507')['state'], 'rule_projected_closed')

    def test_official_ordinary_krx_dates_and_rule_year_end(self):
        self.assertFalse(self.generation['catalog']['venues']['krx']['notice_review']['complete'])
        for day in ('20250103','20260105','20261015'):
            row=self.row(self.generation,'krx',day)
            self.assertEqual(row['state'],'rule_projected_open')
            self.assertEqual(row['windows'][0],dict(window_code='regular',start='09:00:00',end='15:30:00'))
            self.assertNotIn('krx-monitor-times',row['proof']['source_ids'])
        self.assertEqual(self.row(self.generation,'krx','20260103')['state'],'rule_projected_closed')
        self.assertEqual(self.row(self.generation,'krx','20260102')['windows'],[])
        # KASI's starred 2025 Constitution Day is explicitly NOT a holiday.
        self.assertEqual(self.row(self.generation,'nxt','20250717')['state'],'rule_projected_open')
        self.assertEqual(self.row(self.generation,'nxt','20260717')['state'],'confirmed_closed')
        # Synthetic annual coverage exercises Article 4(4), not an assertion
        # that a 2028/2029 annual publication has already been obtained.
        catalog=copy.deepcopy(self.generation['catalog'])
        nxt=catalog['venues']['nxt']
        nxt['annual']['2028']=dict(nxt['annual']['2027'],holidays=['20281229'])
        self.assertEqual(self.o.entry_for('20281228','nxt',catalog,self.generation['sources'],{},self.root)['state'],'rule_projected_closed')
        self.assertEqual(self.o.entry_for('20281227','nxt',catalog,self.generation['sources'],{},self.root)['state'],'rule_projected_open')
        self.assertEqual(self.o.nxt_year_end('2029',{'holidays':[]},[]),'20291231')

    def test_official_monitor_failure_and_new_notice_are_scoped(self):
        def broken_monitor(url,form=None):
            if url==self.specs['krx-monitor-times']['url']:return b'{}'
            return self.fetch(url,form)
        result=self.o.refresh(self.root,CONTRACT,broken_monitor,self.now)
        self.assertEqual(self.row(result,'krx','20261015')['state'],'rule_projected_open')
        self.assertEqual(result['failures']['krx-monitor-times']['kind'],'monitor')
        notices=self.o.collect_notices(self.fetch)
        notices['nxt-notice-999']='<h2 class="tit">General news</h2><div class="board-bx" id="conDiv">Office news<!-- E : 관리자'.encode()
        with patch.object(self.o,'collect_notices',return_value=notices):
            result=self.o.refresh(self.root,CONTRACT,self.fetch,self.now)
        self.assertEqual(self.row(result,'nxt','20261015')['state'],'rule_projected_open')
        notices['nxt-notice-999']='<h2 class="tit">2026년 10월 20일 휴장 안내</h2><div class="board-bx" id="conDiv">휴장 안내<!-- E : 관리자'.encode()
        with patch.object(self.o,'collect_notices',return_value=notices):
            result=self.o.refresh(self.root,CONTRACT,self.fetch,self.now)
        self.assertEqual(self.row(result,'nxt','20261020')['state'],'unverified')
        self.assertEqual(self.row(result,'nxt','20261021')['state'],'rule_projected_open')
        self.assertTrue(result['failures']['nxt-notice-999']['candidate_raw_sha256'])
        # Rule-list change is relevant even before its effective date is read.
        url=self.specs['nxt-reg-list-1']['url']
        def changed_rule_list(u,form=None):
            raw=self.fetch(u,form)
            return raw.replace(b'data-nttNo="21"',b'data-nttNo="999"') if u==url else raw
        result=self.o.refresh(self.root,CONTRACT,changed_rule_list,self.now)
        self.assertEqual(self.row(result,'nxt','20261015')['state'],'unverified')
        self.assertEqual(result['failures']['nxt-reg-list-1']['scopes'][0]['reason'],'related_change_effective_range_unresolved')
        def unreadable_rule_list(u,form=None):
            return b'{}' if u==url else self.fetch(u,form)
        result=self.o.refresh(self.root,CONTRACT,unreadable_rule_list,self.now)
        self.assertEqual(self.row(result,'nxt','20261015')['state'],'unverified')

    def test_p3_archive_keeps_price_walk_without_c1_refresh(self):
        module=runpy.run_path(str(CONTRACT.parents[3]/'scripts/nxt-archive.py'))
        main=module['main']
        def fail_walk(*args):raise RuntimeError('walk fixture fails')
        with patch.dict(main.__globals__,trading_days=fail_walk), patch.object(self.o,'safe_refresh') as refresh, patch('sys.argv',['nxt-archive.py','--out',str(self.root/'archive'),'--contract',str(CONTRACT),'--calendar-only']):
            with self.assertRaisesRegex(RuntimeError,'walk fixture fails'):main()
        refresh.assert_not_called()
        self.assertFalse((self.root/'official-calendar.json').exists())

    def test_p3_daemon_does_not_start_legacy_wait_helper(self):
        module=runpy.run_path(str(CONTRACT.parents[3]/'scripts/nxt-archive-daily.py'))
        main=module['main']
        with patch.dict(main.__globals__,write_status=lambda *a,**k:None), patch.dict(main.__globals__,wait_with_rule_refresh=unittest.mock.Mock()), patch.object(main.__globals__['time'],'sleep',side_effect=RuntimeError('wait boundary')), patch('sys.argv',['nxt-archive-daily.py','--archive-root',str(self.root/'archive')]):
            with self.assertRaisesRegex(RuntimeError,'wait boundary'):main()
            main.__globals__['wait_with_rule_refresh'].assert_not_called()
    def test_retained_legacy_wait_helper_refreshes_offline(self):
        module=runpy.run_path(str(CONTRACT.parents[3]/'scripts/nxt-archive-daily.py'))
        wait=module['wait_with_rule_refresh']
        clock=[0.0]; calls=[]
        def tick(seconds):clock[0]+=seconds
        def refresh(root,contract):
            calls.append(clock[0])
            if len(calls)==1:
                # Real failure/retention path; next scheduled call recovers.
                def down(*args):raise TimeoutError('fixture')
                self.o.refresh(root,contract,down,self.now)
            else:self.o.refresh(root,contract,self.fetch,self.now+self.o.timedelta(minutes=30))
        with patch.object(self.o,'safe_refresh',side_effect=refresh), patch.object(c,'refresh_rule_projection'), patch.object(c,'projection_evidence',return_value={}), patch.object(wait.__globals__['time'],'monotonic',side_effect=lambda:clock[0]), patch.object(wait.__globals__['time'],'sleep',side_effect=tick):
            wait(1801,str(self.root/'archive'))
        self.assertEqual(calls,[0.0,1800.0])
        status=json.loads((self.root/'official-calendar-status.json').read_bytes())
        self.assertTrue(all(x['state']=='verified' for x in status['sources'].values()))

    def test_atomic_immutable_and_candle_repair_mode_preservation(self):
        import _candle_repair_common as crc
        target = self.root / 'immutable-proof.json'
        c.atomic(target, b'{"ok":1}\n', immutable=True)
        self.assertEqual(target.read_bytes(), b'{"ok":1}\n')
        # Rewriting identical bytes succeeds idempotently.
        c.atomic(target, b'{"ok":1}\n', immutable=True)
        # Conflicting content raises RuntimeError and leaves original intact.
        with self.assertRaisesRegex(RuntimeError, 'immutable file conflict'):
            c.atomic(target, b'{"ok":2}\n', immutable=True)
        self.assertEqual(target.read_bytes(), b'{"ok":1}\n')
        # _candle_repair_common.atomic_bytes: new file gets 0o644, existing preserves mode.
        new_file = self.root / 'candle-new.csv'
        crc.atomic_bytes(new_file, b'a,b\n')
        self.assertEqual(new_file.stat().st_mode & 0o777, 0o644)
        new_file.chmod(0o640)
        crc.atomic_bytes(new_file, b'a,b\n1,2\n')
        self.assertEqual(new_file.stat().st_mode & 0o777, 0o640)
        self.assertEqual(new_file.read_bytes(), b'a,b\n1,2\n')

if __name__=='__main__':unittest.main()
