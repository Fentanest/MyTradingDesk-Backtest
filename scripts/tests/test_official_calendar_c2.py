"""C2 transition checks; fixed C1 source bytes are never modified."""
import copy
import importlib.util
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

class OfficialC2Tests(unittest.TestCase):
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
            payload=cutover.official_payload(root,CONTRACT,reader,reader)
            self.assertEqual((payload['schema_version'],payload['mode']),(4,'official'))
            self.assertNotIn('watermark',payload)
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
                if admitted:runner.health(health,root,1,100,0)
                else:
                    with self.assertRaises(runner.Stop):runner.health(health,root,1,100,0)
