from __future__ import annotations

from pathlib import Path

from lean_backend.service import ensure_runtime_support_files


def build_runtime_support_layout(tmp_path: Path) -> Path:
    ensure_runtime_support_files(tmp_path)
    return tmp_path
