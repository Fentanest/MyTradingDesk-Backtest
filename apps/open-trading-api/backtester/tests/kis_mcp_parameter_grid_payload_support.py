from __future__ import annotations


def build_sample_parameter_grid_payload() -> list[dict[str, int | str]]:
    return [
        {"name": "fast", "min": 5, "max": 15, "step": 5},
        {"name": "slow", "min": 20, "max": 30, "step": 10},
    ]
