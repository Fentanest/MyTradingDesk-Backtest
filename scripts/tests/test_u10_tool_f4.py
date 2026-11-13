import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from test_u10_prep import coordinate, u
from test_u10_health_sampler import metrics, sampler


class U10ToolF4Tests(unittest.TestCase):
    def exercise(self, folder, calendar_confirmed):
        source, state, health, config = (folder/n for n in ('input.json', 'state.json', 'health.json', 'auth'))
        document = dict(family='reimport', coordinates=[coordinate()])
        source.write_text(json.dumps(document))
        config.write_text('')  # Fake curl only; no credentials or network.
        config.chmod(0o600)
        observer = sampler.HTTP('http://fake.invalid', str(config))
        now, uptime, calendar_calls = [100.0], [10], [0]
        trace, samples, deadlines = [], [], []
        previous = sampler.parse_metrics(metrics(10, 10, 0, 10))
        status = dict(run_id='fixture', coordinate_count=1, calls=20, remaining_calls=80,
                      artifact_sha256='a'*64, inspecting=False, applying=False,
                      inspection_result={'inspection': 'complete'},
                      settled_count=0, applied_count=0, unsettled_count=0, failed_count=0)

        def curl(command, **_):
            method = command[command.index('--request') + 1]
            path = command[command.index('--url') + 1].removeprefix('http://fake.invalid')
            trace.append((method, path))
            self.assertEqual(method, 'GET')
            if path == '/metrics':
                uptime[0] += 5
                raw = (metrics(10, 10, 0, uptime[0]) if calendar_confirmed else
                       metrics(uptime[0], uptime[0], 0, uptime[0]))
            elif path.startswith('/api/market-calendar?'):
                calendar_calls[0] += 1
                if calendar_confirmed and calendar_calls[0] <= 2:
                    now[0] += 3
                    return subprocess.CompletedProcess(command, 28, '\n000', 'fake error body must not be saved')
                raw = json.dumps(dict(state='confirmed_open' if calendar_confirmed else 'unknown'))
            else:
                raw = json.dumps(status)
            return subprocess.CompletedProcess(command, 0, raw + '\n200', '')

        def guard(waiting=False):
            nonlocal previous
            sample, previous = sampler.observe(observer, previous, source, state)
            samples.append(sample)
            sampler.save(health, sample)
            if sample['observation_failures']:
                self.assertFalse(sample['calendar_ready'])
                # Calendar failure remains visible while run/metrics are read.
                self.assertTrue(sample['calendar_diagnostics'])
                self.assertTrue(u.health(health, folder, 1, 10, 0))
            return u.health(health, folder, 1, 10, 0, waiting=waiting)

        gateway = u.HTTP('http://fake.invalid', None)
        request = gateway.request

        def record_request(*args, **kwargs):
            deadlines.append(kwargs['deadline'])
            return request(*args, **kwargs)

        execution = u.Runner(state, u.plan(document), gateway, guard, poll=5, timeout=20, action_interval=0)
        batch = execution.state['batches'][0]
        batch['run_id'] = 'fixture'  # Already issued; never repeat inspect.
        execution.persist()
        identity = state.read_bytes()
        with patch.object(u.subprocess, 'run', side_effect=curl), \
                patch.object(u.time, 'monotonic', side_effect=lambda: now[0]), \
                patch.object(gateway, 'request', side_effect=record_request):
            self.assertEqual(execution.wait(batch, 'inspection'), status)
            before, after = json.loads(identity), json.loads(state.read_text())
            old_events, new_events = before.pop('events'), after.pop('events')
            self.assertEqual(after, before)  # Same run, cursor, budget and pending state.
            self.assertEqual(new_events[:-1], old_events)
            self.assertEqual(len(new_events), len(old_events)+1)
            observation = dict(new_events[-1]); self.assertTrue(observation.pop('at'))
            self.assertEqual(observation, dict(event='observation',run_id='fixture',calls=20,
                delta_calls=None,phase='inspection',settled=0,observed=None))
        self.assertEqual(batch['run_id'], 'fixture')
        self.assertIsNone(execution.state['pending'])
        self.assertTrue(all(method == 'GET' for method, _ in trace))
        self.assertNotIn('fake error body', json.dumps(samples))
        return samples, deadlines, now[0]

    def test_calendar_timeout_records_diagnostic_and_reads_same_run_without_post(self):
        with tempfile.TemporaryDirectory() as directory:
            samples, deadlines, elapsed = self.exercise(Path(directory), True)
        failed = [s for s in samples if s['observation_failures']]
        self.assertEqual(len(failed), 2)
        self.assertEqual(failed[0]['observation_failures'], [dict(
            endpoint='calendar', kind='timeout', http_status=None, timeout=True, elapsed_seconds=3)])
        self.assertTrue(all('observation_temporarily_unavailable' in s['calendar_diagnostics'] for s in failed))
        self.assertTrue(samples[-1]['calendar_ready'])
        self.assertEqual(samples[-1]['observation_failures'], [])
        self.assertEqual(deadlines, [120])
        self.assertEqual(elapsed, 106)

    def test_calendar_unknown_keeps_read_only_wait_and_diagnostic(self):
        with tempfile.TemporaryDirectory() as directory:
            samples, deadlines, _ = self.exercise(Path(directory), False)
        self.assertEqual(deadlines, [120])
        self.assertTrue(all(not s['calendar_ready'] and not s['observation_failures'] for s in samples))
        self.assertTrue(all('calendar_target_not_confirmed_open' in s['calendar_diagnostics'] for s in samples))


if __name__ == '__main__':
    unittest.main()
