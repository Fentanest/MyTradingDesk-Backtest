from __future__ import annotations

from pathlib import Path


def install_runtime_env(monkeypatch, tmp_path: Path) -> None:
    monkeypatch.setenv("DATA_ROOT", str(tmp_path / "data"))
    monkeypatch.setenv("LEAN_WORKSPACE_ROOT", str(tmp_path / "workspace"))
    monkeypatch.setenv("TRADING_API_GATEWAY_URL", "http://example-gateway:2997")
    monkeypatch.setenv("LEAN_BACKTEST_TIMEOUT_SECONDS", "456")
    monkeypatch.setenv("LEAN_IMAGE_PULL_TIMEOUT_SECONDS", "789")
    monkeypatch.setenv("LEAN_MAX_CONCURRENT_RUNS", "3")
    monkeypatch.setenv("KIS_API_TIMEOUT", "33")
