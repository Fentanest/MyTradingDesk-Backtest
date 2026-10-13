from __future__ import annotations

from types import SimpleNamespace

from kis_mcp.tools import backtest


def install_optimize_preset_stubs(monkeypatch) -> None:
    monkeypatch.setattr(
        backtest,
        "render_preset_yaml",
        lambda strategy_id, overrides=None: "metadata:\n  name: demo\nstrategy:\n  id: demo\n",
    )
    monkeypatch.setattr(
        backtest,
        "get_preset_summary",
        lambda strategy_id: SimpleNamespace(name=strategy_id),
    )
