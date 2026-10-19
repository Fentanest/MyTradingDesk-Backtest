#!/usr/bin/env python3
"""Fingerprint file metadata for Compose recreation; never read secret values."""

from __future__ import annotations

import argparse
import hashlib
import json
import stat
from pathlib import Path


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
    # Only names/timestamps/sizes enter this hash, never file contents.
    return hashlib.sha256(json.dumps(metadata).encode("utf-8")).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    print(secret_files_fingerprint(parser.parse_args().directory))
