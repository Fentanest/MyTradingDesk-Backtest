import copy
import datetime as dt
import json
from pathlib import Path
import tempfile
import time
import unittest

from test_u10_prep import coordinate, u
from test_u10_health_sampler import metrics, sampler
from test_u10_tool_f1 import FakeGateway


class PageFailureGateway(FakeGateway):
    """Existing run with 120 saved pages and its 121st reservation failed."""
    def __init__(self, persistent=False):
        super().__init__([coordinate('000150')])
        self.persistent = persistent
        self.cursor = dict(next_to='20040514', termination=None)
        self.pages = list(range(120))
        self.reservations = []
        self.candidate = dict(termination='page_fetch_failed', calls=121, remaining_calls=391,
                              cursor=self.cursor, pending=None)
        self.status = dict(approval_file_sha256=None, run_id='fixture', coordinate_count=1, calls=3977, remaining_calls=61559,
                           artifact_sha256='a'*64, inspecting=False, applying=False,
                           inspection_result={'inspection': 'complete'},
                           settled_count=0, applied_count=0, unsettled_count=0, failed_count=0)

    def request(self, method, path, body=None, **kwargs):
        if method == 'POST' and path.endswith('/inspect'):
            assert body['intent'] == dict(run_id='fixture', artifact_sha256='', coordinates=[])
            self.trace.append((method, path, body))
            self.inspects += 1
            self.candidate['calls'] += 1
            self.candidate['remaining_calls'] -= 1
            self.status['calls'] += 1
            self.status['remaining_calls'] -= 1
            self.reservations.append(copy.deepcopy(self.candidate))
            if not self.persistent:
                self.pages.append(self.candidate['calls'])
                self.cursor['termination'] = 'range_complete'
                self.candidate['termination'] = 'range_complete'
            self.status['artifact_sha256'] = str(self.inspects)*64
            return dict(run_id='fixture')
        if '?coordinate_index=' in path:
            self.trace.append((method, path, body))
            return dict(approval_file_sha256=None, run_id='fixture', index=0, coordinate=self.coordinates[0],
                        artifact_sha256=self.status['artifact_sha256'],
                        eligible=not self.persistent and self.inspects > 0,
                        candidate=copy.deepcopy(self.candidate))
        return super().request(method, path, body, **kwargs)


class RoundGateway(FakeGateway):
    def __init__(self, rounds):
        super().__init__([coordinate(f'{j:06}') for j in range(len(rounds[0]))])
        self.rounds = rounds

    def request(self, method, path, body=None, **kwargs):
        if method == 'POST' and path.endswith('/inspect'):
            self.trace.append((method, path, body))
            self.inspects += 1
            return dict(run_id='fixture')
        candidates = self.rounds[self.inspects]
        artifact = f'{self.inspects + 1:064x}'
        if '?coordinate_index=' in path:
            index = int(path.split('=')[-1])
            c = candidates[index]
            detail = dict(run_id='fixture', index=index, coordinate=self.coordinates[index],
                          artifact_sha256=artifact, eligible=c['termination'] == 'range_complete',
                          candidate=c)
            if self.coordinates[index] in self.applied:
                detail['receipt'] = dict(run_id='fixture', coordinate=self.coordinates[index],
                                         projection='applied', manifest_sha256=artifact)
                detail['settlement'] = dict(result='settled', manifest_sha256=artifact)
            return detail
        if method == 'POST' and path.endswith('/apply'):
            self.trace.append((method, path, body))
            assert body['intent']['artifact_sha256'] == artifact
            self.applied = [c for c, d in zip(self.coordinates, candidates) if d['termination'] == 'range_complete']
            return dict(run_id='fixture')
        self.status = dict(run_id='fixture', approval_file_sha256=None, coordinate_count=len(candidates),
                           calls=sum(c.get('calls', 0) for c in candidates), remaining_calls=100,
                           artifact_sha256=artifact, inspecting=False, applying=False,
                           inspection_result={'inspection':'complete'},
                           settled_count=len(self.applied), applied_count=len(self.applied),
                           unsettled_count=0, failed_count=0)
        if self.applied:
            self.status['application_result'] = {'application':'complete'}
        return super().request(method, path, body, **kwargs)


def failed(calls, observed, *, modern=False):
    candidate = dict(termination='page_fetch_failed', calls=calls, remaining_calls=512-calls,
                     cursor=dict(termination=None), pending=None,
                     last_page_failure_at=dt.datetime.fromtimestamp(observed, dt.timezone.utc).isoformat())
    if modern:
        candidate.update(consecutive_page_fetch_failures=calls, last_page_failure_class='http:500:EGW00201')
        if calls == 3:
            candidate['termination'] = u.PERMANENT_PAGE_FETCH_FAILED
    return candidate


class U10ToolF3Tests(unittest.TestCase):
    def exercise(self, folder, persistent):
        gateway = PageFailureGateway(persistent)
        source, state, health = (folder/n for n in ('input.json', 'state.json', 'health.json'))
        document = dict(family='reimport', coordinates=gateway.coordinates)
        source.write_text(json.dumps(document))
        planned = u.plan(document)
        failed_samples, observations = [], {}

        def guard(waiting=False):
            calls = gateway.candidate['calls']
            count = observations.get(calls, 0)
            observations[calls] = count + 1
            failed = gateway.candidate['termination'] == 'page_fetch_failed'
            # Read the same bad window twice, then a fresh idle window.
            # Historical failures remain in the counters of the idle window.
            total_failed = 7 + gateway.inspects
            current = sampler.parse_metrics(metrics(200, 200-total_failed, total_failed, 20))
            previous = sampler.parse_metrics(metrics(196, 197-total_failed, total_failed-1, 15)) if failed and count < 2 else dict(current, uptime=15)
            sample = dict(observed_unix=time.time(), calendar_ready=True,
                          flow_scope='gateway_kis_business_http_do', counters=current,
                          **sampler.flow(previous, current))
            sample['alarm'] = ['no_completed_requests'] if sample['idle_observed'] else []
            sampler.save(health, sample)
            if sample['error_rate'] > 0:
                self.assertEqual(sample['error_rate'], .25)
                with self.assertRaisesRegex(u.Stop, 'error-rate threshold'):
                    u.health(health, folder, 1, 10, 0, page_fetch_wait=True)
                failed_samples.append(sample)
            return u.health(health, folder, 1, 10, 0, waiting=waiting, page_fetch_wait=True)

        runner = u.Runner(state, planned, gateway, guard, poll=0, action_interval=0)
        runner.state['batches'][0]['run_id'] = 'fixture'
        runner.persist()
        identity = (runner.state['bundle_id'], runner.state['plan_sha256'])
        runner.run()
        self.assertEqual(identity, (runner.state['bundle_id'], runner.state['plan_sha256']))
        self.assertIsNone(runner.state['pending'])
        self.assertTrue(failed_samples)
        self.assertTrue(all(s['counters']['http_failure'] >= 7 for s in failed_samples))
        self.assertEqual(gateway.pages[:120], list(range(120)))
        self.assertTrue(all(r['cursor'] == dict(next_to='20040514', termination=None)
                            and r['pending'] is None for r in gateway.reservations))
        posts = [(p, b) for method, p, b in gateway.trace if method == 'POST']
        self.assertEqual(sum(p.endswith('/challenges') for p, _ in posts),
                         sum(p.endswith(('/inspect', '/apply')) for p, _ in posts))
        keys = [b['idempotency_key'] for p, b in posts if p.endswith(('/inspect', '/apply'))]
        self.assertEqual(len(keys), len(set(keys)))
        return runner, gateway, planned, guard

    def test_page_fetch_failed_resumes_same_run_cursor_and_budget_then_completes(self):
        with tempfile.TemporaryDirectory() as directory:
            runner, gateway, _, _ = self.exercise(Path(directory), False)
            self.assertEqual(gateway.inspects, 1)
            self.assertEqual((gateway.candidate['calls'], gateway.candidate['remaining_calls']), (122, 390))
            self.assertEqual((gateway.status['calls'], gateway.status['remaining_calls']), (3978, 61558))
            self.assertEqual(gateway.pages, list(range(120)) + [122])
            self.assertEqual(runner.state['page_fetch_failure_count'], 1)
            self.assertTrue(runner.state['batches'][0]['settled'])
            self.assertEqual(runner.state['summary'], dict(applied_count=1, incomplete_count=0))

    def test_all_excluded_skips_apply_and_survives_reentry(self):
        with tempfile.TemporaryDirectory() as directory:
            runner, gateway, planned, guard = self.exercise(Path(directory), True)
            self.assertEqual(gateway.inspects, 2)  # Third failure stops before a fourth reservation.
            self.assertEqual((gateway.candidate['calls'], gateway.candidate['remaining_calls']), (123, 389))
            self.assertEqual((gateway.status['calls'], gateway.status['remaining_calls']), (3979, 61557))
            self.assertEqual(runner.state['page_fetch_failure_count'], 3)
            exclusion = runner.state['batches'][0]['excluded_permanent_failures'][0]
            self.assertEqual(exclusion['reason'], u.PERMANENT_PAGE_FETCH_FAILED)
            self.assertEqual(exclusion['coordinate'], gateway.coordinates[0])
            self.assertIsNotNone(exclusion['observed_at'])
            self.assertEqual(runner.state['summary']['applied_count'], 0)
            self.assertFalse(any(p.endswith('/apply') for _, p, _ in gateway.trace))
            posts = sum(m == 'POST' for m, _, _ in gateway.trace)
            runner = u.Runner(runner.path, planned, gateway, guard, poll=0, action_interval=0)
            runner.run()
            self.assertEqual(sum(m == 'POST' for m, _, _ in gateway.trace), posts)
            self.assertEqual(runner.state['page_fetch_failure_count'], 3)
            self.assertEqual(runner.state['summary']['permanent_failures'], [exclusion])

    def runner_for_rounds(self, folder, rounds):
        gateway = RoundGateway(rounds)
        planned = u.plan(dict(family='reimport', coordinates=gateway.coordinates))
        runner = u.Runner(Path(folder)/'state.json', planned, gateway, lambda **_: None, poll=0, action_interval=0)
        runner.state['batches'][0]['run_id'] = 'fixture'
        runner.persist()
        return runner, gateway, planned

    def test_three_repeated_failures_isolate_only_one_and_settle_the_healthy_coordinate(self):
        for modern in (False, True):
            with self.subTest(modern=modern), tempfile.TemporaryDirectory() as folder:
                now = time.time()
                rounds = [[failed(i, now+i, modern=modern),
                           dict(termination='range_complete' if i == 3 else 'runtime_window_elapsed',
                                calls=int(i == 3), last_successful_call=int(i == 3))]
                          for i in range(1, 4)]
                runner, gateway, _ = self.runner_for_rounds(folder, rounds)
                runner.run()
                batch = runner.state['batches'][0]
                self.assertEqual(gateway.applied, [gateway.coordinates[1]])
                self.assertEqual(gateway.inspects, 2)
                self.assertTrue(batch['processed'])
                self.assertEqual(batch['applied_count'], 1)
                self.assertEqual(runner.state['page_fetch_failure_count'], 3)
                excluded = batch['excluded_permanent_failures']
                self.assertEqual(excluded, [dict(index=0, coordinate=gateway.coordinates[0],
                    reason=u.PERMANENT_PAGE_FETCH_FAILED, termination=rounds[-1][0]['termination'],
                    run_id='fixture', artifact_sha256=batch['artifact_sha256'],
                    failure_class=rounds[-1][0].get('last_page_failure_class'),
                    observed_at=rounds[-1][0]['last_page_failure_at'])])
                self.assertEqual(runner.state['summary']['permanent_failure_count'], 1)
                self.assertEqual(runner.state['burst_page_fetch_failures'], [])
                runner.recheck_application(batch, time.monotonic()+5, lambda: True)

    def test_ten_permanent_failures_spread_over_time_do_not_stop_healthy_work(self):
        with tempfile.TemporaryDirectory() as folder:
            now = time.time() - 6000
            candidates = [dict(termination='runtime_window_elapsed', calls=0)] * 11
            rounds = []
            for j in range(10):
                for i in range(1, 4):
                    candidates[j] = failed(i, now+j*600+i*15, modern=True)
                    rounds.append(candidates.copy())
            rounds[-1][-1] = dict(termination='range_complete', calls=1, last_successful_call=1)
            runner, gateway, _ = self.runner_for_rounds(folder, rounds)
            runner.run()
            self.assertEqual(gateway.applied, [gateway.coordinates[-1]])
            self.assertEqual(runner.state['page_fetch_failure_count'], 30)
            self.assertEqual(runner.state['summary']['permanent_failure_count'], 10)
            self.assertEqual(runner.state['summary']['applied_count'], 1)

    def test_five_consecutive_failures_in_five_minutes_stop_without_duplicate_sends(self):
        with tempfile.TemporaryDirectory() as folder:
            now = time.time() - 60
            runner, gateway, planned = self.runner_for_rounds(folder, [[failed(1, now+i) for i in range(5)]])
            with self.assertRaisesRegex(u.Stop, 'short-window consecutive burst limit'):
                runner.run()
            self.assertEqual(runner.state['page_fetch_failure_count'], 5)
            self.assertEqual(len(runner.state['burst_page_fetch_failures']), 5)
            again = u.Runner(runner.path, planned, gateway, lambda **_: None, poll=0, action_interval=0)
            with self.assertRaisesRegex(u.Stop, 'short-window consecutive burst limit'):
                again.run()
            self.assertFalse(any(m == 'POST' for m, _, _ in gateway.trace))
            self.assertEqual(again.state['page_fetch_failure_count'], 5)

    def test_legacy_ten_audit_failures_nine_recovered_one_unresolved(self):
        with tempfile.TemporaryDirectory() as directory:
            coords = [coordinate(f'{i:06}') for i in range(9)] + [coordinate('001440')]
            planned = u.plan(dict(family='reimport', coordinates=coords))
            path = Path(directory)/'state.json'
            runner = u.Runner(path, planned, None, lambda **_: None)
            batch = runner.state['batches'][0]
            batch.update(run_id='db4365949bb3-fixture', page_fetch_failures={
                str(i): dict(calls=335, consecutive=1) for i in range(10)})
            runner.state['page_fetch_failure_count'] = 10
            runner.persist()
            runner = u.Runner(path, planned, None, lambda **_: None)
            batch = runner.state['batches'][0]
            status = dict(artifact_sha256='a'*64, applying=False)
            details = [dict(run_id=batch['run_id'], index=i, coordinate=c,
                            artifact_sha256='a'*64, candidate=dict(
                                termination='range_complete' if i < 9 else 'page_fetch_failed',
                                calls=336 if i < 9 else 335, remaining_calls=177,
                                cursor=dict(termination=None), pending=None)) for i, c in enumerate(coords)]
            identity = (runner.state['bundle_id'], runner.state['plan_sha256'], batch['run_id'])
            runner.page_fetch_failures(batch, status, details)
            self.assertEqual(runner.state['page_fetch_failure_count'], 10)
            self.assertEqual(sum(f['consecutive'] for f in batch['page_fetch_failures'].values()), 1)
            self.assertEqual(batch['page_fetch_failures']['9'], dict(calls=335, consecutive=1))
            self.assertEqual(identity, (runner.state['bundle_id'], runner.state['plan_sha256'], batch['run_id']))
            # A spent reservation with no committed response is not recovery.
            details[9]['candidate'].update(termination='runtime_window_elapsed', calls=336)
            runner.page_fetch_failures(batch, status, details)
            self.assertEqual(batch['page_fetch_failures']['9']['consecutive'], 1)
            # A committed retry is recovery even before coordinate completion.
            details[9]['candidate']['last_successful_call'] = 336
            runner.page_fetch_failures(batch, status, details)
            self.assertEqual(batch['page_fetch_failures']['9']['consecutive'], 0)
            self.assertEqual(runner.state['page_fetch_failure_count'], 10)


if __name__ == '__main__':
    unittest.main()
