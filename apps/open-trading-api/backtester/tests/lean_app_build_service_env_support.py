from __future__ import annotations

from pathlib import Path

from lean_app_runtime_env_seed_support import install_runtime_env
from lean_backend.app import build_service


def build_service_with_runtime_env(monkeypatch, tmp_path: Path):
    install_runtime_env(monkeypatch, tmp_path)
    return build_service()
