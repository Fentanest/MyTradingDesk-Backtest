#!/usr/bin/env python3
"""Fingerprint file metadata for Compose recreation; never read secret values."""

from __future__ import annotations

import argparse
from pathlib import Path
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

try:
    from _mtd_common.secret_materializer import (  # noqa: E402
        secret_files_fingerprint,
    )
except ModuleNotFoundError:  # standalone copy (deploy fixture)
    import hashlib
    import json
    import stat

    def secret_files_fingerprint(directory: Path) -> str:
        try:
            paths = sorted(directory.iterdir())
        except FileNotFoundError:
            return "missing"
        metadata = []
        for path in paths:
            info = path.lstat()
            if stat.S_ISREG(info.st_mode):
                metadata.append((path.name, info.st_mtime_ns, info.st_size))
        return hashlib.sha256(json.dumps(metadata).encode("utf-8")).hexdigest()

__all__ = ["secret_files_fingerprint"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    print(secret_files_fingerprint(parser.parse_args().directory))
