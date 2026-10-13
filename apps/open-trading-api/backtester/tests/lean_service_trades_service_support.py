from __future__ import annotations

from pathlib import Path

from lean_service_service_builder_support import build_test_service


def build_service(tmp_path: Path):
    return build_test_service(tmp_path, gateway=object())
