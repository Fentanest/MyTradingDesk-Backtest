import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
THIS_TEST = Path(__file__).resolve().relative_to(ROOT)
SOURCE_SUFFIXES = {".go", ".rs", ".py", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".sh"}
SKIP_PARTS = {".git", ".worktrees", "node_modules", "target", ".next"}

class N18AftermarketCodeContracts(unittest.TestCase):
    def test_abolished_order_codes_remain_only_in_wire_rejects_and_reject_tests(self):
        patterns = {
            "kis_07": re.compile(r'(?:ord_dvsn|ORD_DVSN).{0,96}["\']07["\']|["\']07["\'].{0,96}(?:ord_dvsn|ORD_DVSN)', re.I | re.S),
            "kiwoom_62": re.compile(r'(?:trde_tp|TrdeTp).{0,96}["\']62["\']|["\']62["\'].{0,96}(?:trde_tp|TrdeTp)', re.I | re.S),
        }
        # These are deny boundaries, not generators: transport rejects the
        # abolished value, and the transport regression proves zero sends.
        allow_with_purpose = {
            "kis_07": {
            },
            # P1: the Kiwoom client (the only wire reject) was deleted, so the
            # abolished code must now appear nowhere.
            "kiwoom_62": {
            },
        }
        allow = {name: set(entries) for name, entries in allow_with_purpose.items()}
        found = {name: set() for name in patterns}
        for path in ROOT.rglob("*"):
            relative_path = path.relative_to(ROOT)
            if (
                not path.is_file()
                # The scanner's own regex literals and multiline fixtures are
                # evidence for coverage, not production code candidates.
                or relative_path == THIS_TEST
                or path.suffix not in SOURCE_SUFFIXES
                or SKIP_PARTS.intersection(relative_path.parts)
            ):
                continue
            relative = relative_path.as_posix()
            text = path.read_text(encoding="utf-8", errors="ignore")
            for name, pattern in patterns.items():
                if pattern.search(text):
                    found[name].add(relative)
        self.assertEqual(found, allow)

    def test_generation_patterns_cover_multiline_representative_literals(self):
        kis = re.compile(r'(?:ord_dvsn|ORD_DVSN).{0,96}["\']07["\']', re.I | re.S)
        kiwoom = re.compile(r'(?:trde_tp|TrdeTp).{0,96}["\']62["\']', re.I | re.S)
        self.assertRegex('ord_dvsn:\n    "07"', kis)
        self.assertRegex('"trde_tp":\n    "62"', kiwoom)

if __name__ == "__main__":
    unittest.main()
