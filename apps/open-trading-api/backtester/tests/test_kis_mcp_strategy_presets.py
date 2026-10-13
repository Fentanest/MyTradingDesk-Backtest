from __future__ import annotations

from kis_mcp_strategy_runtime_test_support import list_strategy_runtime_presets


def test_strategy_runtime_lists_shared_presets() -> None:
    presets = list_strategy_runtime_presets()

    assert any(item["id"] == "sma_crossover" for item in presets)
