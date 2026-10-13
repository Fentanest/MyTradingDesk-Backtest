from __future__ import annotations

from kis_mcp.parameter_grid import build_parameter_combinations


def build_seeded_random_parameter_combinations(
    params: list[dict[str, int | str]],
) -> list[dict[str, int]]:
    return build_parameter_combinations(params, search_type="random", max_samples=3, seed=7)
