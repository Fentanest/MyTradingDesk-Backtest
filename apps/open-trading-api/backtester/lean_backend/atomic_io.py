"""Internal atomic JSON write helpers aligned with WTS mtd_shared.atomic_io."""

from __future__ import annotations

import json
import os
import time
from pathlib import Path
from typing import Any


def fsync_directory(directory: Path) -> None:
    """Flush directory entries to durable storage."""
    descriptor = os.open(directory, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def write_json_atomic(
    path: Path,
    payload: Any,
    *,
    ensure_ascii: bool = True,
    separators: tuple[str, str] | None = None,
    indent: int | None = None,
    sort_keys: bool = False,
) -> None:
    """Write JSON atomically through a sibling temp file and ``os.replace``."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(
        f".{path.name}.{os.getpid()}.{time.time_ns()}.tmp"
    )
    try:
        with temporary.open("x", encoding="utf-8") as handle:
            json.dump(
                payload,
                handle,
                ensure_ascii=ensure_ascii,
                separators=separators,
                indent=indent,
                sort_keys=sort_keys,
            )
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
        fsync_directory(path.parent)
    finally:
        temporary.unlink(missing_ok=True)
