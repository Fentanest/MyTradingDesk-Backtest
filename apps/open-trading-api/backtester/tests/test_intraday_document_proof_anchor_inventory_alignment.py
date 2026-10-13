from __future__ import annotations

import re
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
INVENTORY_PATH = Path(__file__).resolve().parent / "test_intraday_document_proof_suite_inventory.py"


def _mentioned_test_names() -> set[str]:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    return set(re.findall(r"test_[A-Za-z0-9_]+\.py", document_text))


def _inventory_test_names() -> set[str]:
    inventory_text = INVENTORY_PATH.read_text(encoding="utf-8")
    return set(re.findall(r"test_[A-Za-z0-9_]+\.py", inventory_text))


def test_document_mentions_only_inventory_tracked_proof_tests() -> None:
    mentioned = _mentioned_test_names()
    tracked = _inventory_test_names()
    missing = sorted(mentioned - tracked)
    assert not missing, (
        "document proof anchors missing from proof-suite inventory: "
        + ", ".join(missing)
    )
