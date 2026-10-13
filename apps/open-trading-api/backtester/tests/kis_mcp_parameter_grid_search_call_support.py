from __future__ import annotations

from kis_mcp.parameter_grid import build_parameter_combinations


def build_grid_parameter_combinations(
    params: list[dict[str, int | str]],
) -> list[dict[str, int]]:
    return build_parameter_combinations(params, search_type="grid")
