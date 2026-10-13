#!/usr/bin/env python3
"""Copy the canonical domestic session contract into isolated build contexts."""

from __future__ import annotations

import json
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "contracts/domestic-session-contract.json"
OUTPUTS = (
    ROOT / "strategy_builder/frontend/src/generated/domestic-session-contract.json",
)


def main() -> int:
    if sys.argv[1:] not in ([], ["--check"]):
        raise SystemExit("usage: gen_domestic_session_contract.py [--check]")
    source = SOURCE.read_bytes()
    payload = json.loads(source)
    if payload.get("version") != 3 or payload.get("timezone") != "Asia/Seoul":
        raise SystemExit("canonical domestic session contract must be version 3 / Asia/Seoul")

    check = sys.argv[1:] == ["--check"]
    mismatches: list[str] = []
    for output in OUTPUTS:
        if check:
            if not output.is_file() or output.read_bytes() != source:
                mismatches.append(output.relative_to(ROOT).as_posix())
        else:
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(source)
    if mismatches:
        print(json.dumps({"mismatches": mismatches}, ensure_ascii=False))
        return 1
    print(f"domestic session contract mirrors: outputs={len(OUTPUTS)} check={check}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
