import json
from pathlib import Path
import tempfile
import unittest

from test_u10_prep import coordinate, u
from test_u10_health_sampler import metrics, sampler


class FakeGateway:
    def __init__(self, coordinates, waiting=False, reason=None):
        self.coordinates, self.waiting, self.reason = coordinates, waiting, reason
        self.trace, self.applied = [], []
        self.polls = self.inspects = 0
        self.status = None
        self.uptime = 10
        self.failure = None
        self.approval_sha = 'b'*64
        self.approval_count = 0

    def request(self, method, path, body=None, **_):
        self.trace.append((method, path, body))
        if path.endswith('/reimport/status'):
            return dict(current_approval_source='operational', badrow_policy_version=1, current_approval_revision=1,
                        current_approval_file_sha256=self.approval_sha, current_approval_entry_count=self.approval_count, runs=[])
        if path.endswith('/collectors/status'):
            return dict(paused=True, drained=True)
        if path.endswith('/challenges'):
            return dict(challenge_id='fake')
        if method == 'POST' and path.endswith('/inspect'):
            self.inspects += 1
            self.status = dict(approval_file_sha256=self.approval_sha, run_id='fixture', coordinate_count=len(self.coordinates),
                               calls=self.inspects, remaining_calls=100,
                               artifact_sha256=None if self.waiting else 'a'*64,
                               inspecting=self.waiting, applying=False,
                               inspection_result={'inspection': 'inspecting' if self.waiting else 'complete'},
                               settled_count=0, applied_count=0, unsettled_count=0, failed_count=0)
            return dict(run_id='fixture')
        if method == 'POST' and path.endswith('/apply'):
            # Mirrors operator.rs:363-365: the server skips ineligible candidates.
            self.applied = [c for j, c in enumerate(self.coordinates) if not (self.reason and j == 0)]
            self.status.update(application_result={'application': 'complete'},
                               settled_count=len(self.applied), applied_count=len(self.applied))
            return dict(run_id='fixture')
        if path.endswith('?coordinates=true'):
            base = path.split('?')[0]
            return dict(approval_file_sha256=self.status['approval_file_sha256'], run_id='fixture', artifact_sha256=self.status['artifact_sha256'],
                        coordinates=[self.request('GET', base + '?coordinate_index=' + str(j))
                                     for j in range(len(self.coordinates))])
        if '?coordinate_index=' in path:
            index = int(path.split('=')[-1])
            excluded = index == 0 and self.reason is not None
            window = self.reason is not None and index == 1 and self.inspects == 1
            return dict(approval_file_sha256=self.status['approval_file_sha256'], row_exceptions_applied=[], run_id='fixture', artifact_sha256='a'*64, index=index,
                        coordinate=self.coordinates[index], eligible=not (excluded or window),
                        failure_summary=[self.reason] if excluded else [],
                        candidate={'termination': 'runtime_window_elapsed' if window else 'range_complete'})
        self.polls += 1
        if self.waiting and self.polls >= 4:
            self.status.update(inspecting=False, artifact_sha256='a'*64,
                               inspection_result={'inspection': 'complete'})
        if self.failure:
            self.status.update(self.failure)
        return dict(self.status)

    def get(self, path, deadline, authenticated=False):
        # Sampler's GETs do not advance the runner's deterministic transition.
        self.trace.append(('GET', path, None))
        if path == '/metrics':
            self.uptime += 5
            active = self.status is not None
            completed = active and not self.status['inspecting']
            return metrics(10 + int(active), 10 + int(completed), 0, self.uptime)
        if path.startswith('/api/market-calendar?'):
            return '{"state":"confirmed_open"}'
        return json.dumps(self.status)


class U10ToolF1Tests(unittest.TestCase):
    def test_approval_mismatch_stops_before_inspect_or_challenge(self):
        with tempfile.TemporaryDirectory() as directory:
            gateway = FakeGateway([coordinate()])
            planned = u.plan(dict(family='reimport', coordinates=gateway.coordinates,
                                 row_exception_approval=dict(approval_file_sha256='c'*64, entry_count=18)))
            execution = u.Runner(Path(directory)/'state.json', planned, gateway, lambda **_: None, poll=0)
            with self.assertRaisesRegex(u.Stop, 'approval SHA/count mismatch'):
                execution.run()
            self.assertEqual(gateway.inspects, 0)
            self.assertFalse(any(method == 'POST' for method, _, _ in gateway.trace))

    def test_approved_exclusion_report_binds_snapshot_receipt_and_old_state(self):
        with tempfile.TemporaryDirectory() as directory:
            rows = [dict(date='19850919', violation_kind='ohlc_outside_range', raw_row_sha256='d'*64,
                         approval_ref='fixture approval', page_evidence=[dict(page_index=2,
                         raw_response_ref='candle-ingestion/provider-raw/'+'e'*64+'.json',
                         response_sha256='e'*64, provider_document_id='f'*64)])]

            class Approved(FakeGateway):
                def request(self, method, path, body=None, **kwargs):
                    value = super().request(method, path, body, **kwargs)
                    if '?coordinate_index=' in path:
                        value['row_exceptions_applied'] = rows
                        if self.applied:
                            value['receipt'] = dict(run_id='fixture', coordinate=self.coordinates[0],
                                                    manifest_sha256='a'*64, projection='applied')
                            value['settlement'] = dict(manifest_sha256='a'*64, result='settled')
                    return value

            gateway = Approved([coordinate()])
            gateway.approval_count = 18
            planned = u.plan(dict(family='reimport', coordinates=gateway.coordinates,
                                 row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=18)))
            path = Path(directory)/'state.json'
            execution = u.Runner(path, planned, gateway, lambda **_: None, poll=0, action_interval=0)
            execution.run()
            report = execution.state['summary']['row_exception_applied'][0]
            self.assertEqual(report['approval_file_sha256'], 'b'*64)
            self.assertEqual(report['artifact_sha256'], 'a'*64)
            self.assertEqual(report['row_exceptions_applied'], rows)
            # Current image/list changes do not replace a stored run snapshot.
            gateway.approval_sha = 'c'*64
            before = gateway.inspects
            u.Runner(path, planned, gateway, lambda **_: None, poll=0).run()
            self.assertEqual(gateway.inspects, before)
            # Missing new state fields mean no exceptions; preserve old digest.
            old_plan = u.plan(dict(family='reimport', coordinates=gateway.coordinates))
            old = u.Runner(Path(directory)/'old.json', old_plan, gateway, lambda **_: None)
            old.check_run_approval({})
            before = len(gateway.trace)
            with self.assertRaisesRegex(u.Stop, 'requires expected row exception approval'):
                old.action(0, 'inspect', dict(run_id='', coordinates=gateway.coordinates))
            self.assertEqual(len(gateway.trace), before)
            with self.assertRaisesRegex(u.Stop, 'snapshot mismatch'):
                old.check_run_approval(dict(approval_file_sha256='b'*64))

    def test_wait_first_send_without_completion_or_artifact_uses_get_only(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            source, state, health = (folder/n for n in ('input.json', 'state.json', 'health.json'))
            document = dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=[coordinate()])
            source.write_text(json.dumps(document))
            gateway = FakeGateway(document['coordinates'], waiting=True)
            previous = sampler.parse_metrics(metrics(10, 10, 0, 10))
            pending_samples = []
            execution = None

            def guard(waiting=False):
                nonlocal previous
                sample, previous = sampler.observe(gateway, previous, source, state)
                sampler.save(health, sample)
                if 'artifact_pending' in sample['alarm']:
                    pending_samples.append(sample)
                    before = len(gateway.trace)
                    with self.assertRaises(u.Stop):
                        execution.action(0, 'inspect', dict(run_id='fixture', artifact_sha256='', coordinates=[]))
                    self.assertEqual(len(gateway.trace), before)
                return u.health(health, folder, 1, 10, 0, waiting=waiting)

            # Use the saved sample for action probes, so they cannot resample/recurse.
            def checked_guard(waiting=False):
                if not waiting and gateway.status and gateway.status['inspecting']:
                    return u.health(health, folder, 1, 10, 0)
                return guard(waiting)

            planned = u.plan(document)
            execution = u.Runner(state, planned, gateway, checked_guard, poll=0, action_interval=0)
            execution.action(0, 'inspect', dict(run_id='', artifact_sha256='', coordinates=document['coordinates']))
            # Re-entry must reach wait without passing the new-action health guard.
            execution = u.Runner(state, planned, gateway, checked_guard, poll=0, action_interval=0)
            execution.run()
            self.assertGreaterEqual(len(pending_samples), 2)
            self.assertTrue(all(s['error_rate'] == -1 and s['completed_delta'] == 0 for s in pending_samples))
            self.assertTrue(any(s['attempts_delta'] == 1 for s in pending_samples))
            posts = [p for method, p, _ in gateway.trace if method == 'POST']
            self.assertEqual(sum(p.endswith('/inspect') for p in posts), 1)
            self.assertEqual(sum(p.endswith('/apply') for p in posts), 1)
            self.assertEqual(len(posts), 4)  # One challenge per action.
            self.assertTrue(execution.state['batches'][0]['settled'])

    def test_failed_run_and_completed_missing_artifact_stop(self):
        with tempfile.TemporaryDirectory() as directory:
            gateway = FakeGateway([coordinate()])
            execution = u.Runner(Path(directory)/'state.json', u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=gateway.coordinates)),
                                 gateway, lambda **_: None, poll=0)
            execution.action(0, 'inspect', dict(coordinates=gateway.coordinates))
            batch = execution.state['batches'][0]
            for result, message in [('failed', 'failed/interrupted'), ('complete', 'missing artifact')]:
                gateway.failure = dict(artifact_sha256=None, inspecting=False, inspection_result={'inspection': result})
                with self.assertRaisesRegex(u.Stop, message):
                    execution.wait(batch, 'inspection')
                alarms = sampler.run_alarms(gateway.status, batch, 'reimport')
                self.assertIn('artifact_unavailable', alarms)
                self.assertNotIn('artifact_pending', alarms)
            self.assertFalse(any(p.endswith('/apply') for _, p, _ in gateway.trace))

    def test_integrity_exclusion_keeps_other_coordinate_resume_and_apply(self):
        with tempfile.TemporaryDirectory() as directory:
            coordinates = [coordinate('000020'), coordinate('000040')]
            gateway = FakeGateway(coordinates, reason='candidate_integrity_or_proof_failed')
            path = Path(directory)/'state.json'
            execution = u.Runner(path, u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=coordinates)),
                                 gateway, lambda **_: None, poll=0, action_interval=0)
            execution.run()
            batch = json.loads(path.read_text())['batches'][0]
            self.assertEqual(batch['excluded_provider_integrity'], [dict(index=0, coordinate=coordinates[0],
                             reason=gateway.reason, run_id='fixture', artifact_sha256='a'*64)])
            self.assertEqual(gateway.inspects, 2)
            self.assertEqual(gateway.applied, [coordinates[1]])
            self.assertFalse(batch['settled'])
            self.assertEqual(execution.state['summary'], dict(applied_count=1, incomplete_count=1))
            before = sum(method == 'POST' for method, _, _ in gateway.trace)
            execution.run()
            self.assertEqual(sum(method == 'POST' for method, _, _ in gateway.trace), before)

    def test_other_ineligible_reason_stops_without_apply_or_resume(self):
        with tempfile.TemporaryDirectory() as directory:
            gateway = FakeGateway([coordinate(), coordinate('000040')], reason='existing_dates_missing')
            execution = u.Runner(Path(directory)/'state.json', u.plan(dict(family='reimport', row_exception_approval=dict(approval_file_sha256='b'*64, entry_count=0), coordinates=gateway.coordinates)),
                                 gateway, lambda **_: None, poll=0, action_interval=0)
            with self.assertRaisesRegex(u.Stop, 'dates missing or integrity'):
                execution.run()
            self.assertEqual(gateway.inspects, 1)
            self.assertFalse(any(p.endswith('/apply') for _, p, _ in gateway.trace))


if __name__ == '__main__':
    unittest.main()
