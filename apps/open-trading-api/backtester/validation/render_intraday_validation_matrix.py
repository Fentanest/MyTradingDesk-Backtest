#!/usr/bin/env python3
"""Render the intraday preset validation matrix as a readable checklist.

This script does not run tests by itself. It turns the machine-readable matrix
into a concise operator checklist so we can keep Phase 5 validation scope
stable across presets, watch-bot invariants, and future smoke runs.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import load_matrix

DEFAULT_MATRIX_PATH = Path(__file__).with_name("intraday_preset_matrix.json")


def render_section(title: str, cases: list[dict[str, Any]]) -> str:
    lines = [f"## {title}", ""]
    for case in cases:
        strategy_id = case["strategy_id"]
        timeframe = case["signal_timeframe"]
        symbols = case.get("symbols", [])
        symbol_text = f" / symbols={','.join(symbols)}" if symbols else ""
        lines.append(f"- `{strategy_id}` / timeframe={timeframe}{symbol_text}")
        for check in case.get("checks", []):
            lines.append(f"  - [ ] {check}")
        lines.append("")
    return "\n".join(lines).rstrip()


def main() -> int:
    parser = argparse.ArgumentParser(description="Render intraday preset validation checklist")
    parser.add_argument(
        "--matrix",
        default=str(DEFAULT_MATRIX_PATH),
        help="Path to the intraday preset validation matrix JSON",
    )
    parser.add_argument(
        "--section",
        choices=("all", "backtest", "watchbot"),
        default="all",
        help="Render only one section if needed",
    )
    args = parser.parse_args()

    matrix = load_matrix(Path(args.matrix))
    sections: list[str] = [
        f"# Intraday Preset Validation Matrix",
        "",
        f"- version: {matrix.get('version', 'unknown')}",
        f"- description: {matrix.get('description', '').strip()}",
        "",
    ]

    if args.section in {"all", "backtest"}:
        sections.append(
            render_section("Backtest smoke cases", matrix.get("backtest_smoke_cases", []))
        )
        sections.append("")

    if args.section in {"all", "watchbot"}:
        sections.append(
            render_section("Watch-bot invariant cases", matrix.get("watchbot_invariant_cases", []))
        )
        sections.append("")

    print("\n".join(part for part in sections if part).rstrip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
