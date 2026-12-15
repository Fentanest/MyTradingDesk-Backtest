"""Tests for D547 NXT_ARCHIVE_CONTACT User-Agent handling in scripts/nxt-archive.py."""

from __future__ import annotations

import importlib.util
import os
import sys
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT_PATH = REPO_ROOT / "scripts" / "nxt-archive.py"


def _load_module():
    scripts_dir = str(REPO_ROOT / "scripts")
    if scripts_dir not in sys.path:
        sys.path.insert(0, scripts_dir)
    spec = importlib.util.spec_from_file_location("nxt_archive_under_test", SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class NxtArchiveUserAgentTests(unittest.TestCase):
    def test_unset_or_blank_contact_uses_contactless_default_ua(self) -> None:
        with mock.patch.dict(os.environ, {"NXT_ARCHIVE_CONTACT": ""}, clear=False):
            mod = _load_module()
            self.assertEqual(mod.UA, "mytradingdesk-archiver/1.0 (NXT daily OHLCV archive)")
            self.assertEqual(
                mod.build_user_agent("   "),
                "mytradingdesk-archiver/1.0 (NXT daily OHLCV archive)",
            )

    def test_configured_contact_is_included_in_ua(self) -> None:
        with mock.patch.dict(
            os.environ, {"NXT_ARCHIVE_CONTACT": "ops@example.invalid"}, clear=False
        ):
            mod = _load_module()
            self.assertEqual(
                mod.UA,
                "mytradingdesk-archiver/1.0 (NXT daily OHLCV archive; contact ops@example.invalid)",
            )


if __name__ == "__main__":
    unittest.main()
