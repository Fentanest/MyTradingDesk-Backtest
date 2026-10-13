from __future__ import annotations

from kis_mcp import strategy_runtime


def list_strategy_runtime_presets() -> list[dict[str, object]]:
    return strategy_runtime.list_preset_summaries()
