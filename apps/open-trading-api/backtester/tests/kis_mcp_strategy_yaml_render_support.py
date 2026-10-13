from __future__ import annotations

from kis_mcp import strategy_runtime


def render_strategy_runtime_preset_yaml(
    preset_id: str,
    overrides: dict[str, object],
) -> str:
    return strategy_runtime.render_preset_yaml(preset_id, overrides)
