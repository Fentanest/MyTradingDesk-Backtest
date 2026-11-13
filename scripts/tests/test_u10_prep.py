import contextlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('u10_prep', Path(__file__).resolve().parents[1] / 'u10-prep.py')
u = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(u)


def coordinate(code='0000D0'):
    return dict(venue='krx', period='D', code=code, start='19850101', target='20261013')


@contextlib.contextmanager
def server(fail_apply=False, eligible=True, status_override=None):
    trace, runs, bindings, deliveries, coordinates = [], {}, {}, {}, {}
    paused = [True]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args): pass
        def do_GET(self): self.respond('GET')
        def do_POST(self): self.respond('POST')
        def respond(self, method):
            body = json.loads(self.rfile.read(int(self.headers.get('Content-Length', '0'))) or b'null')
            trace.append((method, self.path, body))
            status, result = 200, {}
            if self.path.endswith('/reimport/status'):
                result = dict(current_approval_source='operational', badrow_policy_version=1, current_approval_revision=1, current_approval_file_sha256='b'*64, current_approval_entry_count=0, runs=[])
            elif self.path.endswith('/collectors/status'):
                result = dict(paused=paused[0], drained=paused[0])
            elif self.path.endswith('/challenges'):
                cid = 'challenge-' + str(len(bindings))
                bindings[cid] = body
                result = dict(challenge_id=cid)
            elif method == 'POST' and '/collectors/' in self.path:
                action = self.path.split('/')[-1]
                expected = dict(operation_class='ingestion_collectors_' + action, scope=body['scope'], idempotency_key=body['idempotency_key'])
                assert bindings[body['challenge_id']] == expected
                assert body['scope'] == {'request_id':'collectors'}
                paused[0] = action == 'drain'
                result = dict(paused=paused[0], drained=paused[0])
            elif self.path.endswith('/registrations'):
                result = dict(request_id='registered-' + body['symbol'], duplicate=False, state='queued')
            elif method == 'POST':
                family, action = self.path.split('/')[-2:]
                intent = body['intent']
                _, expected = u.intent_binding(family, action, intent, body['idempotency_key'])
                assert bindings[body['challenge_id']] == expected
                key = body['idempotency_key']
                deliveries[key] = deliveries.get(key, 0) + 1
                rid = intent['run_id'] or ('run-' + key)
                if action == 'inspect':
                    if rid not in runs:
                        coordinates[rid] = intent['coordinates']
                        runs[rid] = dict(approval_file_sha256='b'*64, run_id=rid, coordinate_count=len(intent['coordinates']), calls=1, remaining_calls=65535,
                                         artifact_sha256='a'*64, inspecting=False, applying=False, inspection_result={'inspection':'complete'},
                                         settled_count=0, applied_count=0, unsettled_count=0, failed_count=0)
                    result = dict(run_id=rid, inspection='accepted')
                elif action == 'apply':
                    runs[rid].update(application_result={'application':'complete'}, settled_count=runs[rid]['coordinate_count'], applied_count=runs[rid]['coordinate_count'])
                    result = dict(run_id=rid, application='accepted')
                    if fail_apply and deliveries[key] == 1:
                        status = 503  # accepted upstream, delivery outcome unknown
            else:
                rid = self.path.split('/')[-1].split('?')[0]
                if self.path.endswith('?coordinates=true'):
                    result = dict(approval_file_sha256='b'*64, run_id=rid, artifact_sha256='a'*64, coordinates=[
                        dict(approval_file_sha256='b'*64, row_exceptions_applied=[], run_id=rid, artifact_sha256='a'*64, index=i, coordinate=c, eligible=eligible,
                             candidate={'termination': 'range_complete' if eligible else 'cap_reached'})
                        for i, c in enumerate(coordinates[rid])])
                elif '?' in self.path:
                    result = dict(eligible=eligible, candidate={'termination': 'range_complete' if eligible else 'cap_reached'})
                else:
                    result = status_override if status_override is not None else runs[rid]
            raw = json.dumps(result).encode()
            self.send_response(status)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)
    http = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    worker = threading.Thread(target=http.serve_forever, daemon=True)
    worker.start()
    try:
        yield 'http://127.0.0.1:' + str(http.server_port), trace, deliveries
    finally:
        http.shutdown()
        http.server_close()
        worker.join()


class U10PrepTests(unittest.TestCase):
    def test_operational_snapshot_mismatch_stops_before_inspect(self):
        class Gateway:
            def __init__(self, value): self.value, self.calls = value, []
            def request(self, method, path, **kwargs):
                self.calls.append((method, path))
                return self.value
        with tempfile.TemporaryDirectory() as directory:
            planned = u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='a'*64, entry_count=18), coordinates=[coordinate()]))
            old = dict(current_approval_file_sha256='a'*64, current_approval_entry_count=18, runs=[])
            changed = old | dict(current_approval_source='operational', badrow_policy_version=1, current_approval_revision=2, current_approval_file_sha256='b'*64)
            for status in (old, changed):
                gateway = Gateway(status)
                runner = u.Runner(Path(directory)/'state.json', planned, gateway, lambda **_:None)
                with self.assertRaises(u.Stop): runner.check_current_approval()
                self.assertEqual(gateway.calls, [('GET', '/api/system/ops/candle-ingestion/reimport/status')])

    def test_recovered_reset_receive_preserves_failed_history_without_ack(self):
        coordinate = dict(coordinate='candle-store/krx/W/005930.csv', start='20250106', target='20261005')
        status = dict(run_id='recovered-run', artifact_sha256='a'*64, coordinate_count=1,
                      settled_count=1, unsettled_count=0, unsettled=[], unsettled_omitted=False,
                      applying=False, inspection_result={'inspection':'complete'},
                      application_result={'application':'failed', 'error':'GenerationBusy: parser occupied'})
        original = json.dumps(status, sort_keys=True)
        with tempfile.TemporaryDirectory() as directory, server(status_override=status) as (base, trace, _):
            runner = u.Runner(Path(directory)/'state.json',
                              u.plan(dict(family='period-reset', coordinates=[coordinate])),
                              u.HTTP(base, None), lambda **_:None, action_interval=0)
            batch = runner.state['batches'][0]
            batch.update(run_id=status['run_id'], artifact_sha256=status['artifact_sha256'])
            runner.persist()
            runner.receive()
            self.assertEqual(json.dumps(status, sort_keys=True), original)
            event = next(e for e in runner.state['events'] if e['event']=='settled')
            self.assertEqual(event['historical_application_result'], status['application_result'])
            posts = [p for method,p,_ in trace if method=='POST']
            self.assertEqual(sum(p.endswith('/registrations') for p in posts), 1)
            self.assertFalse(any(p.endswith(('/acknowledge','/apply','/inspect')) for p in posts))
            body = next(b for _,p,b in trace if p.endswith('/registrations'))
            self.assertEqual((body['required_start_ts'],body['required_end_ts']), (1736121600,1791158400))

    def test_datepin_receive_persists_and_replays_exact_approved_ranges(self):
        coordinates = [
            dict(coordinate='candle-store/krx/W/005930.csv', start='20250106', target='20261005'),
            dict(coordinate='candle-store/index/krx/M/001.csv', start='20250101', target='20260901'),
        ]
        with tempfile.TemporaryDirectory() as directory, server() as (base, trace, _):
            path = Path(directory)/'state.json'
            planned = u.plan(dict(family='period-reset', coordinates=coordinates))
            runner = u.Runner(path, planned, u.HTTP(base, None), lambda **_:None, poll=0, action_interval=0)
            runner.run()
            runner.receive()
            bodies = [b for _, p, b in trace if p.endswith('/registrations')]
            self.assertEqual(bodies, [
                dict(asset='equity_kr', market='krx', timeframe='W', symbol='005930',
                     required_start_ts=1736121600, required_end_ts=1791158400),
                dict(asset='index_kr', market='krx', timeframe='M', symbol='001',
                     required_start_ts=1735689600, required_end_ts=1788220800),
            ])
            self.assertEqual(json.loads(path.read_text())['required_ranges'], planned['required_ranges'])
            runner = u.Runner(path, planned, u.HTTP(base, None), lambda **_:None, action_interval=0)
            runner.receive()
            self.assertEqual(sum(p.endswith('/registrations') for _, p, _ in trace), 2)
            changed = u.plan(dict(family='period-reset', coordinates=[
                coordinates[0] | dict(target='20260928'), coordinates[1]]))
            with self.assertRaisesRegex(u.Stop, 'fixed plan changed'):
                u.Runner(path, changed, u.HTTP(base, None), lambda **_:None)
            # Reset intent is still the existing exact list of paths.
            inspect = next(b for _, p, b in trace if p.endswith('/inspect'))
            self.assertEqual(inspect['intent']['coordinates'], [c['coordinate'] for c in coordinates])

    def test_datepin_missing_or_invalid_range_blocks_receive(self):
        c = 'candle-store/krx/W/005930.csv'
        for dates in [dict(start='20250230', target='20261005'),
                      dict(start='20261012', target='20261005'),
                      dict(start='2025016', target='20261005')]:
            with self.assertRaises((u.Stop, ValueError)):
                u.plan(dict(family='period-reset', coordinates=[dict(coordinate=c, **dates)]))
        with tempfile.TemporaryDirectory() as directory, server() as (base, trace, _):
            runner = u.Runner(Path(directory)/'state.json',
                              u.plan(dict(family='period-reset', coordinates=[c])),
                              u.HTTP(base, None), lambda **_:None)
            with self.assertRaisesRegex(u.Stop, 'approved start/target'):
                runner.receive()
            self.assertEqual(trace, [])

    def test_resume_after_cancelled_drain_or_failed_run(self):
        with tempfile.TemporaryDirectory() as directory, server() as (base, trace, _):
            source, state = Path(directory)/'input.json', Path(directory)/'state.json'
            source.write_text(json.dumps(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate()])))
            planned = u.plan(json.loads(source.read_text()))
            runner = u.Runner(state, planned, u.HTTP(base, None), lambda **_:None)
            runner.collector('drain')
            args = ['u10-prep.py', 'resume', '--input', str(source), '--state', str(state),
                    '--gateway', base, '--auth-config', str(Path(directory)/'auth'), '--execute',
                    '--health-file', str(Path(directory)/'health'), '--disk-path', directory,
                    '--min-free-bytes', '1', '--max-rps', '1']
            Path(args[args.index('--auth-config')+1]).touch(mode=0o600)
            for failed in (False, True):
                if failed:
                    runner = u.Runner(state, planned, u.HTTP(base, None), lambda **_:None)
                    runner.collector('drain')
                    runner.state['batches'][0].update(run_id='failed-run', settled=False)
                    runner.state['pending'] = dict(action='apply', batch=0, intent={'run_id':'failed-run'})
                    # Drain response lost: preserve and resolve its identity first.
                    runner.state['collector_pending'] = dict(action='drain', binding=dict(
                        operation_class='ingestion_collectors_drain', scope={'request_id':'collectors'},
                        idempotency_key='cancelled-drain'))
                    runner.persist()
                before = json.loads(state.read_text())
                with patch('sys.argv', args), patch.object(u, 'health'):
                    u.main()
                after = json.loads(state.read_text())
                self.assertIsNone(after['collector_pending'])
                self.assertEqual(after['batches'], before['batches'])
                self.assertEqual(after['pending'], before['pending'])
                self.assertFalse(after['events'][-1]['status']['paused'])
            self.assertFalse(any('/reimport/' in p for _, p, _ in trace))

    def test_split_caps_and_exclusions(self):
        planned = u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate(f'{i:06}') for i in range(513)]))
        self.assertEqual(sum(len(b['coordinates']) for b in planned['batches']), 513)
        self.assertTrue(all(len(b['coordinates']) <= 512 and b['estimated_calls'] <= 49152 for b in planned['batches']))
        planned = u.plan(dict(family='period-reset', coordinates=[f'candle-store/krx/W/{i:06}.csv' for i in range(1001)]))
        self.assertEqual([len(b['coordinates']) for b in planned['batches']], [1000, 1])
        for c in ['candle-store/krx/W/008500.csv', 'candle-store/krx/D/005930.csv', 'candle-store/krx/W/AB_123.csv']:
            with self.assertRaises(u.Stop): u.plan(dict(family='period-reset', coordinates=[c]))

    def test_daily_estimate_reserves_prefix_pages_without_changing_range(self):
        c = dict(venue='krx', period='D', code='005930', start='19850104', target='20261014')
        planned = u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[c]), trial=True)
        self.assertEqual(planned['batches'][0]['coordinates'], [c])
        self.assertEqual(planned['batches'][0]['estimated_calls'], 340)
        many = [dict(c, code=f'{i:06}') for i in range(145)]
        planned = u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=many))
        self.assertEqual([len(b['coordinates']) for b in planned['batches']], [144, 1])
        self.assertEqual([b['estimated_calls'] for b in planned['batches']], [48960, 340])

    def test_go_intent_order_and_html_escaping(self):
        ordered, binding = u.intent_binding('reimport', 'inspect', dict(coordinates=[coordinate()], reason='<&>\u2028\u2029'), 'safe-key')
        self.assertEqual(list(ordered), ['run_id', 'artifact_sha256', 'reason', 'coordinates'])
        self.assertIn(r'"reason":"\u003c\u0026\u003e\u2028\u2029"', u.encoded(ordered))
        ordered, _ = u.intent_binding('period-reset', 'confirm-release', dict(confirmed_unreceived=['x'], reason='r'), 'safe-key')
        self.assertEqual(list(ordered), ['confirmed_unreceived', 'run_id', 'artifact_sha256', 'coordinates', 'reason'])
        self.assertTrue(binding['scope']['request_id'].startswith('reimport1:'))

    def test_trial_dry_run_never_challenges(self):
        with tempfile.TemporaryDirectory() as directory, server() as (base, trace, _):
            source, state = Path(directory)/'input.json', Path(directory)/'state.json'
            source.write_text(json.dumps(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate()])))
            result = subprocess.run(['python3', str(SPEC.origin), 'run', '--trial', '--input', str(source), '--state', str(state), '--gateway', base], capture_output=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(trace, [])
            self.assertFalse(state.exists())
            http = u.HTTP(base, None)
            runner = u.Runner(state, u.plan(json.loads(source.read_text()), trial=True), http, lambda **_:None, action_interval=0)
            self.assertTrue(runner.collector('drain')['drained'])
            self.assertFalse(runner.collector('resume')['paused'])
            self.assertTrue(all(path.startswith('/api/system/ops/') for _,path,_ in trace))

    def test_serial_apply_unknown_delivery_resumes_same_binding(self):
        with tempfile.TemporaryDirectory() as directory, server(fail_apply=True) as (base, trace, deliveries):
            path = Path(directory)/'state.json'
            planned = u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate()]), trial=True)
            http = u.HTTP(base, None)
            runner = u.Runner(path, planned, http, lambda **_: None, poll=0, action_interval=0)
            with self.assertRaises(u.Stop): runner.run()
            pending = json.loads(path.read_text())['pending']
            self.assertEqual(pending['action'], 'apply')
            runner = u.Runner(path, planned, http, lambda **_: None, poll=0, action_interval=0)
            runner.run()
            self.assertTrue(runner.state['batches'][0]['settled'])
            self.assertEqual(deliveries[pending['binding']['idempotency_key']], 2)
            posts = [x[1] for x in trace if x[0] == 'POST']
            self.assertEqual(sum(p.endswith('/inspect') for p in posts), 1)
            # Re-running a settled batch does GET verification only.
            before = len(posts)
            runner.run()
            self.assertEqual(sum(x[0]=='POST' for x in trace), before)

    def test_provider_cap_blocks_apply_and_next_run(self):
        with tempfile.TemporaryDirectory() as directory, server(eligible=False) as (base, trace, _):
            http = u.HTTP(base, None)
            runner = u.Runner(Path(directory)/'state.json', u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate()])), http, lambda **_:None, poll=0, action_interval=0)
            with self.assertRaises(u.Stop): runner.run()
            self.assertFalse(any(p.endswith('/apply') for _,p,_ in trace))

    def test_run_observation_503_blocks_admission_alone_and_with_calendar_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'health.json'
            sample = dict(observed_unix=time.time(), rps=1, error_rate=0,
                          calendar_ready=False,
                          alarm=['observation_temporarily_unavailable'])
            def write(endpoints):
                path.write_text(json.dumps(sample | dict(observation_failures=[
                    dict(endpoint=endpoint, http_status=503, timeout=False)
                    for endpoint in endpoints])))
                return path.read_bytes()

            calendar_only = write(['calendar'])
            self.assertTrue(u.health(path, directory, 1, 5, 0))
            self.assertEqual(path.read_bytes(), calendar_only)
            for endpoints in (['run'], ['calendar', 'run']):
                with self.subTest(endpoints=endpoints):
                    before = write(endpoints)
                    with self.assertRaisesRegex(u.Stop, '^provider/binding/calendar alarm$'):
                        u.health(path, directory, 1, 5, 0)
                    self.assertEqual(path.read_bytes(), before)

    def test_health_thresholds_and_freshness_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'health.json'
            sample = dict(observed_unix=time.time(), rps=5, error_rate=0, calendar_ready=True)
            path.write_text(json.dumps(sample))
            u.health(path, directory, 1, 5, 0)
            for changed in [dict(rps=6), dict(error_rate=.1), dict(observed_unix=time.time()-61), dict(alarm='binding_alarm')]:
                path.write_text(json.dumps(sample | changed))
                with self.assertRaises(u.Stop): u.health(path, directory, 1, 5, 0)
            path.write_text(json.dumps(sample | dict(calendar_ready=False)))
            before = path.read_bytes()
            self.assertTrue(u.health(path, directory, 1, 5, 0))
            self.assertEqual(path.read_bytes(), before)
            path.write_text(json.dumps(sample))
            with self.assertRaises(u.Stop): u.health(path, directory, 10**30, 5, 0)


if __name__ == '__main__': unittest.main()
