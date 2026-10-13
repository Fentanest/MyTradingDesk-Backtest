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


def _document_guard_names_from_inventory() -> set[str]:
    inventory_text = PROOF_INVENTORY_PATH.read_text(encoding="utf-8")
    return set(re.findall(r"test_intraday_document_[A-Za-z0-9_]+\.py", inventory_text))


def _mentioned_document_guard_names() -> set[str]:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    return set(re.findall(r"test_intraday_document_[A-Za-z0-9_]+\.py", document_text))


def test_all_inventory_document_guards_are_exposed_in_document() -> None:
    inventory_guards = _document_guard_names_from_inventory()
    mentioned_guards = _mentioned_document_guard_names()
    missing = sorted(inventory_guards - mentioned_guards)
    assert not missing, (
        "proof inventory document guards missing from implementation plan: "
        + ", ".join(missing)
    )
