from __future__ import annotations

from pathlib import Path

from lean_executor_host_path_test_support import translate_host_path_with_self_mounts


def test_host_path_translation_uses_self_mounts(monkeypatch, tmp_path: Path) -> None:
    translated, host_root = translate_host_path_with_self_mounts(monkeypatch, tmp_path)
    assert translated == (host_root / "workspace" / "lean" / "jobs").resolve()
