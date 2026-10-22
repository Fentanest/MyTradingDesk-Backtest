from __future__ import annotations

import re
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = REPO_ROOT / "apps/open-trading-api/backtester/tests"
# BT-P3: its only subject was the deleted strategy_builder frontend tests
# (yamlImporter/yamlSerializer); the plan document still names it historically.
RETIRED_PROOF_TEST_FILES = {"test_intraday_document_builder_yaml_coverage.py"}


def test_document_referenced_intraday_proof_test_files_exist() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    referenced_test_files = sorted(set(re.findall(r"test_intraday_[A-Za-z0-9_]+\.py", document_text)))

    assert referenced_test_files, "document should reference at least one intraday proof test file"

    missing = [
        file_name
        for file_name in referenced_test_files
        if file_name not in RETIRED_PROOF_TEST_FILES and not (TESTS_DIR / file_name).exists()
    ]

    assert not missing, f"document references missing intraday proof test files: {missing}"
