from __future__ import annotations

from kis_mcp_strategy_runtime_test_support import render_strategy_runtime_preset_yaml


def test_strategy_runtime_renders_yaml_with_override_defaults() -> None:
    yaml_text = render_strategy_runtime_preset_yaml(
        "sma_crossover",
        {"fast_period": 7, "slow_period": 30},
    )

    assert "default: 7" in yaml_text
    assert "default: 30" in yaml_text
