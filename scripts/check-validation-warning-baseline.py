#!/usr/bin/env python3
"""Compare lint diagnostics with the tracked validation warning baseline.

The implementation is shared byte-for-byte via ``scripts/_mtd_common`` and covers
cargo-clippy exact Rust warning allowlists and the Ruff ``--select UP,I``
violation set baseline.
"""

from __future__ import annotations

from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.warning_baseline import main  # noqa: E402

if __name__ == "__main__":
    raise SystemExit(main())
