import json
from pathlib import Path
import tempfile
import unittest

from test_u10_health_sampler import metrics, sampler
from test_u10_prep import coordinate, u


class U10ToolF5Tests(unittest.TestCase):
    def test_scope_uses_interval_increase_not_history_and_inflight(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            source, state, health = (folder / n for n in ('input.json', 'state.json', 'health.json'))
            source.write_text(json.dumps(dict(family='reimport', coordinates=[coordinate()])))
            state.write_text('{"batches":[{"coordinates":[]}]}')
            previous = sampler.parse_metrics(metrics().replace('unbounded_attempts_total 0', 'unbounded_attempts_total 1'))

            class Fake:
                unbounded = 1

                def get(self, path, deadline, authenticated=False):
                    if path == '/metrics':
                        return metrics(15, 13, 1, 15).replace('unbounded_attempts_total 0', f'unbounded_attempts_total {self.unbounded}')
                    return '{"state":"confirmed_open"}'

            observer = Fake()
            sample, current = sampler.observe(observer, previous, source, state)
            self.assertEqual(previous['inflight'], 1)
            self.assertEqual(current['inflight'], 1)
            self.assertEqual(sample['alarm'], [])
            self.assertEqual((sample['rps'], sample['error_rate']), (1, 0))
            sampler.save(health, sample)
            self.assertTrue(u.health(health, folder, 1, 10, 0))
            observer.unbounded = 2
            sample, _ = sampler.observe(observer, previous, source, state)
            self.assertEqual(sample['alarm'], ['physical_send_scope_unverified'])
            sampler.save(health, sample)
            with self.assertRaises(u.Stop):
                u.health(health, folder, 1, 10, 0, waiting=True)

    def test_bound_live_application_waits_for_settlement_with_get_only(self):
        for family in ('reimport', 'period-reset'):
            with self.subTest(family=family), tempfile.TemporaryDirectory() as directory:
                folder = Path(directory)
                health = folder / 'health.json'
                coordinates = [coordinate()] if family == 'reimport' else ['candle-store/krx/W/005930.csv']
                batch = dict(run_id='fixture', coordinates=coordinates, artifact_sha256='a' * 64)
                status = dict(run_id='fixture', coordinate_count=1, artifact_sha256='a' * 64,
                              inspection_result={'inspection': 'complete'},
                              application_result={'application': 'applying'}, applying=True,
                              unsettled_count=1, failed_count=0)
                trace, samples = [], []

                def guard(waiting=False):
                    sample = dict(observed_unix=u.time.time(), calendar_ready=True,
                                  flow_scope='gateway_kis_business_http_do',
                                  alarm=sampler.run_alarms(status, batch, family),
                                  **sampler.flow(sampler.parse_metrics(metrics(10, 10, 0, 10)),
                                                 sampler.parse_metrics(metrics(11, 11, 0, 15))))
                    sampler.save(health, sample)
                    samples.append(sample)
                    return u.health(health, folder, 1, 10, 0, waiting=waiting)

                class Fake:
                    def request(self, method, path, **kwargs):
                        trace.append(method)
                        self_case.assertEqual(method, 'GET')
                        kwargs['guard']()
                        if len(trace) == 2:
                            status.update(unsettled_count=0, applying=False,
                                          application_result={'application': 'complete'})
                        return dict(status)

                self_case = self
                execution = u.Runner(folder / 'state.json', dict(family=family, batches=[batch]),
                                     Fake(), guard, poll=0)
                self.assertIs(guard(waiting=True), False)
                self.assertEqual(samples[-1]['alarm'], ['application_pending'])
                with self.assertRaises(u.Stop):
                    execution.action(0, 'inspect', dict(run_id='fixture', coordinates=[]))
                self.assertEqual(trace, [])
                # A stopped application or mismatched binding must still block GET.
                for change in (dict(applying=False), dict(artifact_sha256='b' * 64),
                               dict(run_id='other'), dict(application_result={'application': 'failed'})):
                    original = dict(status)
                    status.update(change)
                    with self.assertRaises(u.Stop):
                        guard(waiting=True)
                    status.clear()
                    status.update(original)
                result = execution.wait(batch, 'application')
                self.assertEqual(result['unsettled_count'], 0)
                self.assertEqual(trace, ['GET', 'GET'])
                self.assertEqual(samples[-1]['alarm'], [])

    def test_interrupted_apply_rechecks_completion_or_stops(self):
        for persistent in (False, True):
            with self.subTest(persistent=persistent), tempfile.TemporaryDirectory() as directory:
                folder = Path(directory)
                health = folder / 'health.json'
                batch = dict(run_id='fixture', coordinates=[coordinate()], artifact_sha256='a' * 64)
                status = dict(run_id='fixture', coordinate_count=1, artifact_sha256='a' * 64,
                              inspection_result={'inspection': 'complete'},
                              application_result={'application': 'applying'}, applying=True,
                              settled_count=0, applied_count=0, unsettled_count=1, failed_count=0)
                trace, deadlines = [], []
                observation = dict(status)

                def guard(waiting=False):
                    alarms = sampler.run_alarms(observation, batch, 'reimport')
                    sampler.save(health, dict(observed_unix=u.time.time(), calendar_ready=True,
                                 flow_scope='gateway_kis_business_http_do', alarm=alarms,
                                 runs=[dict(run_id='fixture', alarms=alarms)],
                                 **sampler.flow(sampler.parse_metrics(metrics(10, 10, 0, 10)),
                                                sampler.parse_metrics(metrics(11, 11, 0, 15)))))
                    return u.health(health, folder, 1, 10, 0, waiting=waiting)

                case = self

                class Fake:
                    def request(self, method, path, **kwargs):
                        case.assertEqual(method, 'GET')
                        kwargs['guard']()
                        trace.append(path)
                        deadlines.append(kwargs['deadline'])
                        if '?coordinate_index=' in path:
                            return dict(run_id='fixture', index=0, coordinate=coordinate(),
                                        artifact_sha256='a' * 64,
                                        receipt=dict(run_id='fixture', coordinate=coordinate(),
                                                     manifest_sha256='a' * 64, projection='applied', error=None),
                                        settlement=dict(manifest_sha256='a' * 64, result='settled'))
                        if len(trace) == 2:
                            status.update(applying=False, application_result={'application': 'interrupted'})
                            observation.update(status)
                        if len(trace) == 3 and not persistent:
                            status.update(application_result={'application': 'complete'},
                                          applied_count=1, settled_count=1, unsettled_count=0)
                            # The sampler may still hold the torn snapshot while
                            # fresh authenticated run/coordinate GETs are complete.
                        return dict(status)

                runner = u.Runner(folder / 'state.json', dict(family='reimport', batches=[batch]),
                                  Fake(), guard, poll=0)
                runner.event('apply', batch=0, run_id='fixture')
                if persistent:
                    with self.assertRaisesRegex(u.Stop, 'application not fully settled'):
                        runner.run()
                    self.assertFalse(runner.state['batches'][0].get('processed', False))
                    self.assertEqual(len(trace), 3)
                else:
                    runner.run()
                    self.assertTrue(runner.state['batches'][0]['settled'])
                    self.assertEqual(runner.state['summary']['applied_count'], 1)
                    self.assertEqual(len(trace), 4)
                    self.assertTrue(trace[-1].endswith('?coordinate_index=0'))
                self.assertEqual(len(set(deadlines)), 1)
                # Neither a recheck nor its success authorizes another POST.
                with self.assertRaises(u.Stop):
                    runner.action(0, 'apply', dict(run_id='fixture', artifact_sha256='a' * 64, coordinates=[]))
                self.assertEqual(len(trace), 3 if persistent else 4)


if __name__ == '__main__':
    unittest.main()
