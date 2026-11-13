"""C2 transition checks against the reviewed packaged source inputs."""
import copy
from contextlib import redirect_stdout
from datetime import datetime
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'scripts'))
import nxt_calendar as calendar
import official_calendar as official
spec=importlib.util.spec_from_file_location('official_cutover',ROOT/'scripts/nxt-calendar-cutover.py')
cutover=importlib.util.module_from_spec(spec)
spec.loader.exec_module(cutover)
CONTRACT=ROOT/'apps/open-trading-api/contracts/candle-slot-contract.json'

def weekend_row(day, venue='nxt'):
    material=f'calendar-rule:weekend|v1|kr|{venue}|Asia/Seoul|20150101|20301231|{day}'
    proof=dict(proof_id='',kind='calendar_rule_confirmed_weekend',provider_record_refs=[],
               raw_response_refs=[],request_hashes=[],response_hashes=[],end_proofs=[],
               source_refs=[material],source_row_hashes=[calendar.digest(material.encode())])
    proof['proof_id']=calendar.digest(json.dumps(proof,ensure_ascii=False,separators=(',',':')).encode())
    return dict(market='kr',venue=venue,date=day,state='confirmed_closed',basis='confirmed',
                source='calendar-rule:weekend',proof=proof)

class OfficialC2Tests(unittest.TestCase):
    def test_prelaunch_weekends_classified_without_ledger_or_payload_rewrite(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            with patch.dict('os.environ',{'IMAGE_REVISION':'prelaunch-test'}):
                generation=official.bootstrap(root/'nxt-archiver',CONTRACT)
            calendar.atomic(root/'nxt-archiver/official-calendar.json',calendar.encode(generation))
            days=[d for d in official.dates('20250101','20250303') if datetime.strptime(d,'%Y%m%d').weekday()>=5]
            self.assertEqual(len(days),18)
            ledger=root/'shared/market-calendar/market-ledger.json'
            calendar.atomic(ledger,calendar.encode(dict(entries=[weekend_row(d) for d in days])))
            before=ledger.read_bytes()
            result=cutover.official_transition_check(root,generation)
            self.assertEqual((result['checked'],result['protected_checked'],result['losses']),(18,0,0))
            self.assertEqual(result['baseline_classification_count'],18)
            self.assertEqual([r['date'] for r in result['baseline_classifications']],days)
            self.assertTrue(all(r['reason']=='retained_prelaunch_derived_weekend' and r['launch']=='20250304'
                                for r in result['baseline_classifications']))
            reader=dict(status='healthy',reader_revision='prelaunch-test',market_ledger_read_versions=[1,2,3],
                        market_ledger_write_version=3,provider_cache_read_versions=[1,2],
                        candle_slot_contract_sha256=calendar.digest(CONTRACT.read_bytes()),
                        schedule_contract_sha256=generation['schedule_contract_sha256'],
                        official_schema_sha256=generation['schema_sha256'],
                        official_calendar=dict(status='binding_required',generation_sha256=generation['generation_sha256']))
            payload=cutover.official_payload(root,CONTRACT,reader,reader)
            self.assertNotIn('transition_check',payload)
            readiness=root/'ready.json';readiness.write_bytes(calendar.encode(dict(status='healthy',calendar_reader=reader)))
            output=io.StringIO()
            with patch.object(sys,'argv',['cutover','--data-root',str(root),'--contract',str(CONTRACT),
                                          '--rust-readiness',str(readiness),'--go-readiness',str(readiness),'--mode','official']),redirect_stdout(output):
                cutover.main()
            result=json.loads(output.getvalue())
            self.assertFalse(result['written'])
            self.assertEqual(result['transition_check']['baseline_classification_count'],18)
            self.assertEqual(ledger.read_bytes(),before)
            self.assertFalse(ledger.with_name('nxt-cutover.json').exists())

    def test_prelaunch_classifier_never_exempts_protected_or_malformed_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);generation=official.bootstrap(root/'nxt-archiver',CONTRACT)
            original=weekend_row('20250104')
            cases=[dict(original,state='confirmed_open'),weekend_row('20250106'),
                   weekend_row('20300105'),weekend_row('20150103','krx'),weekend_row('20250104','other'),
                   weekend_row('20250132'),dict(original,boundary_overrides={'windows':[{'start':'09:00:00','end':'15:30:00'}]}),
                   dict(original,holiday_observation={})]
            for field,value in [('provider_record_refs',['provider']),('raw_response_refs',['raw']),
                                ('official',{'entry':{}}),('proof_id','bad'),('source_refs',[])]:
                row=copy.deepcopy(original);row['proof'][field]=value;cases.append(row)
            missing=copy.deepcopy(original);del missing['proof']['end_proofs'];cases.append(missing)
            ledger=root/'shared/market-calendar/market-ledger.json'
            for i,row in enumerate(cases):
                with self.subTest(case=i):
                    calendar.atomic(ledger,calendar.encode(dict(entries=[row])))
                    before=ledger.read_bytes()
                    with self.assertRaises(RuntimeError):cutover.official_transition_check(root,generation)
                    self.assertEqual(ledger.read_bytes(),before)
            calendar.atomic(ledger,calendar.encode(dict(entries=[original,original])))
            with self.assertRaisesRegex(RuntimeError,'duplicate_accepted_coordinate'):
                cutover.official_transition_check(root,generation)
            # An ordinary postlaunch weekend uses the protected baseline path.
            calendar.atomic(ledger,calendar.encode(dict(entries=[weekend_row('20250308')])))
            result=cutover.official_transition_check(root,generation)
            self.assertEqual((result['protected_checked'],result['baseline_classification_count']),(1,0))

    def test_parity_and_revision_bound_transition_without_watermark(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            with patch.dict('os.environ',{'IMAGE_REVISION':'c2-test'}):
                generation=official.bootstrap(root/'nxt-archiver',CONTRACT)
            calendar.atomic(root/'nxt-archiver/official-calendar.json',calendar.encode(generation))
            official.validate(generation,root/'nxt-archiver',CONTRACT)
            parity=json.loads((CONTRACT.parent/'fixtures/official-calendar/parity.json').read_bytes())
            for case in parity['cases']:
                row=next(e for e in generation['entries'] if (e['venue'],e['date'])==(case['venue'],case['date']))
                self.assertEqual({key:row[key] for key in case['expected']},case['expected'])
            from datetime import datetime
            for case in parity['read_cases']:
                self.assertEqual(official.decision(generation,case['venue'],case['date'],datetime.fromisoformat(case['now'])),case['expected'])
            reader=dict(status='healthy',reader_revision='c2-test',market_ledger_read_versions=[1,2,3],
                        market_ledger_write_version=3,provider_cache_read_versions=[1,2],
                        candle_slot_contract_sha256=calendar.digest(CONTRACT.read_bytes()),
                        schedule_contract_sha256=generation['schedule_contract_sha256'],
                        official_schema_sha256=generation['schema_sha256'],
                        official_calendar=dict(status='binding_required',generation_sha256=generation['generation_sha256']))
            calendar.atomic(root/'shared/market-calendar/market-ledger.json',calendar.encode(dict(schema_version=2,entries=[])))
            payload=cutover.official_payload(root,CONTRACT,reader,reader)
            self.assertEqual((payload['schema_version'],payload['mode']),(4,'official'))
            self.assertNotIn('watermark',payload)
            ledger=root/'shared/market-calendar/market-ledger.json'
            legacy=dict(market='kr',venue='krx',date='20160905',state='confirmed_open')
            ledger.write_bytes(calendar.encode(dict(entries=[legacy])))
            self.assertEqual(cutover.official_transition_check(root,generation)['losses'],0)
            # Same date/direction remains usable when evidence grade changes.
            official_row={**legacy,'state':'rule_projected_open','proof':{'official':{'entry':{}}}}
            ledger.write_bytes(calendar.encode(dict(entries=[official_row])))
            self.assertEqual(cutover.official_transition_check(root,generation)['checked'],1)
            readiness=root/'ready.json'
            readiness.write_bytes(calendar.encode(dict(status='healthy',calendar_reader=reader)))
            binding=ledger.with_name('nxt-cutover.json')
            binding.write_bytes(b'{"schema_version":3}')
            for day,reason in [('20150907','date_unavailable'),('20160914','date_direction_conflict')]:
                ledger.write_bytes(calendar.encode(dict(entries=[dict(legacy,date=day)])))
                before={p.name:p.read_bytes() for p in ledger.parent.iterdir()}
                argv=['cutover','--data-root',str(root),'--contract',str(CONTRACT),
                      '--rust-readiness',str(readiness),'--go-readiness',str(readiness),'--mode','official','--write']
                with patch.object(sys,'argv',argv),self.assertRaisesRegex(RuntimeError,reason):
                    cutover.main()
                self.assertEqual(before,{p.name:p.read_bytes() for p in ledger.parent.iterdir()})
            ledger.write_bytes(calendar.encode(dict(entries=[])))
            for change in ({'reader_revision':'other'},{'market_ledger_read_versions':[1,2]},
                           {'official_calendar':dict(status='input_unavailable')},{'official_schema_sha256':'0'*64}):
                with self.subTest(change=change), self.assertRaises(RuntimeError):
                    cutover.official_payload(root,CONTRACT,reader,{**reader,**change})

    def test_sampler_official_daily_admission_uses_actual_get_shape(self):
        from scripts.tests.test_u10_health_sampler import sampler, runner, metrics
        class Observer:
            official=True
            def get(self,path,deadline,authenticated=False):
                if path=='/metrics':return metrics(10,10,0,15)
                return json.dumps(dict(state='rule_projected_open',basis='rule_projected',
                    official_schedule=dict(date_admissible=self.official,evidence_scope='published_schedule')))
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory); source=root/'input.json'; state=root/'state.json'
            source.write_text(json.dumps(dict(family='reimport',coordinates=[dict(venue='nxt',period='D',code='005930',target='20261013')])))
            state.write_text('{"batches":[{"coordinates":[]}]}')
            observer=Observer(); previous=sampler.parse_metrics(metrics(10,10,0,10))
            for admitted in (True,False):
                observer.official=admitted
                sample,_=sampler.observe(observer,previous,source,state)
                self.assertEqual(sample['calendar_ready'],admitted)
                health=root/'health.json'; sampler.save(health,sample)
                self.assertEqual(sample['alarm'], ['no_completed_requests'])
                self.assertEqual(bool(sample['calendar_diagnostics']), not admitted)
                self.assertTrue(runner.health(health,root,1,100,0))
