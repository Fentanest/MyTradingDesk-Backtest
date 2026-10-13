from __future__ import annotations

import re
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
PROOF_INVENTORY_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "backtester"
    / "tests"
    / "test_intraday_document_proof_suite_inventory.py"
)


def _supporting_guard_names_from_inventory() -> set[str]:
    inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    match = re.search(
        r"REQUIRED_SUPPORTING_PROOF_TESTS = \{(?P<body>.*?)\n\}",
        inventory_text,
        re.DOTALL,
    )
    assert match, "supporting proof inventory block missing from proof suite inventory"
    return set(re.findall(r"test_[A-Za-z0-9_]+\.py", match.group("body")))


def _mentioned_test_names_in_document() -> set[str]:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    return set(re.findall(r"test_[A-Za-z0-9_]+\.py", document_text))


def test_all_inventory_supporting_proof_guards_are_exposed_in_document() -> None:
    supporting_guards = _supporting_guard_names_from_inventory()
    mentioned_guards = _mentioned_test_names_in_document()
    missing = sorted(supporting_guards - mentioned_guards)
    assert not missing, (
        "supporting proof inventory guards missing from implementation plan: "
        + ", ".join(missing)
    )
