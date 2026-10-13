from __future__ import annotations

from pathlib import Path
from typing import Any

from kis_backtest.lean.executor import LeanExecutor


def install_self_mounts(monkeypatch: Any, container_root: Path, host_root: Path) -> None:
    monkeypatch.setattr(
        LeanExecutor,
        "_self_mounts",
        classmethod(lambda cls: ((container_root.resolve(), host_root.resolve()),)),
    )
