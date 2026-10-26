"""Regression for interleaved strace openat results."""

import importlib.util
from pathlib import Path
import unittest


spec = importlib.util.spec_from_file_location(
    "startup_recovery", Path(__file__).resolve().parents[1] / "test-core-startup-recovery.py",
)
startup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(startup)


class TraceParserTest(unittest.TestCase):
    def test_split_failure_is_excluded_and_split_success_is_counted(self):
        trace = '''101 openat(AT_FDCWD, "missing.csv", O_RDONLY|O_CLOEXEC <unfinished ...>
202 openat(AT_FDCWD, "present.csv", O_RDONLY|O_CLOEXEC <unfinished ...>
101 <... openat resumed>) = -1 ENOENT (No such file or directory)
202 <... openat resumed>) = 4</fixture/present.csv>
101 openat(AT_FDCWD, "pending.csv", O_RDONLY <unfinished ...>
'''
        opened = list(startup.successful_readonly_opens(trace))
        self.assertEqual(opened, [
            'openat(AT_FDCWD, "present.csv", O_RDONLY|O_CLOEXEC ) = 4</fixture/present.csv>',
        ])


if __name__ == "__main__":
    unittest.main()
