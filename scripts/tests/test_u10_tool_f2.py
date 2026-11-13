import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from test_u10_prep import coordinate, u
from test_u10_tool_f1 import FakeGateway


class U10ToolF2Tests(unittest.TestCase):
    def exercise(self, failures, timeout):
        gateway = FakeGateway([coordinate()], waiting=True)
        now, failed_at, guards, request_limits = [0.0], [], [], []

        def curl(command, input=None, **_):
            method = command[command.index('--request') + 1]
            path = command[command.index('--url') + 1].removeprefix('http://fake.invalid')
            body = json.loads(input) if input is not None else None
            if (method == 'GET' and path.endswith('/reimport/fixture')
                    and gateway.polls >= 2 and len(failed_at) < failures):
                self.assertTrue(gateway.status['inspecting'])
                self.assertEqual(guards[-1], (now[0], True))
                failed_at.append(now[0])
                request_limits.append(float(command[command.index('--max-time') + 1]))
                gateway.trace.append((method, path, body))
                return subprocess.CompletedProcess(command, 0, '{"error":"reimport_status_unavailable"}\n503', '')
            result = gateway.request(method, path, body)
            return subprocess.CompletedProcess(command, 0, json.dumps(result) + '\n200', '')

        def sleep(seconds):
            now[0] += seconds

        with tempfile.TemporaryDirectory() as directory:
            runner = u.Runner(Path(directory)/'state.json',
                              u.plan(dict(family='reimport', coordinates=gateway.coordinates,
                                          row_exception_approval=dict(approval_file_sha256=gateway.approval_sha, entry_count=0))),
                              u.HTTP('http://fake.invalid', None),
                              lambda waiting=False: guards.append((now[0], waiting)),
                              timeout=timeout, action_interval=0)
            with patch.object(u.subprocess, 'run', side_effect=curl), \
                    patch.object(u.time, 'monotonic', side_effect=lambda: now[0]), \
                    patch.object(u.time, 'sleep', side_effect=sleep):
                if failures == 2:
                    runner.run()
                else:
                    with self.assertRaisesRegex(u.Stop, 'poll deadline'):
                        runner.run()
            state = json.loads(runner.path.read_text())
        return gateway, state, now[0], failed_at, guards, request_limits

    def test_inspecting_run_get_two_503_then_200_without_duplicate_post(self):
        gateway, state, _, failed_at, guards, _ = self.exercise(2, 900)
        self.assertEqual(failed_at, [5, 15])
        self.assertIn((25, True), guards)
        posts = [path for method, path, _ in gateway.trace if method == 'POST']
        self.assertEqual(sum(p.endswith('/inspect') for p in posts), 1)
        self.assertEqual(sum(p.endswith('/apply') for p in posts), 1)
        self.assertEqual(len(posts), 4)  # Exactly one challenge per action.
        self.assertTrue(state['batches'][0]['settled'])
        self.assertIsNone(state['pending'])

    def test_persistent_run_get_503_stops_at_original_poll_deadline(self):
        gateway, state, elapsed, failed_at, guards, limits = self.exercise(100, 22)
        self.assertEqual(failed_at, [5, 15])
        self.assertEqual(limits, [17, 7])
        self.assertEqual(elapsed, 22)
        self.assertEqual(guards[-1], (22, True))
        posts = [path for method, path, _ in gateway.trace if method == 'POST']
        self.assertEqual(sum(p.endswith('/inspect') for p in posts), 1)
        self.assertEqual(len(posts), 2)  # No apply, drain, resume or repeated inspect.
        self.assertEqual(state['batches'][0]['run_id'], 'fixture')
        self.assertNotIn('settled', state['batches'][0])
        self.assertIsNone(state['pending'])


if __name__ == '__main__':
    unittest.main()
