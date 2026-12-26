"""Shared loader/parser/atomic-write helpers for candle repair scripts."""

from __future__ import annotations

import argparse
from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.utils import atomic_write_bytes, load_script_module  # noqa: E402


def load_scanner(scanner_path: Path, name: str):
    return load_script_module(scanner_path, name)


def build_parser(configure) -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    configure(parser)
    return parser


def atomic_bytes(path: Path, body: bytes) -> None:
    try:
        mode = path.stat().st_mode & 0o777
    except FileNotFoundError:
        mode = 0o644
    atomic_write_bytes(path, body, mode=mode)


__all__ = ["atomic_bytes", "build_parser", "load_scanner"]
