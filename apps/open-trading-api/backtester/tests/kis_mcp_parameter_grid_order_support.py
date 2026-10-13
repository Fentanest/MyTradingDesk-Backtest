from __future__ import annotations

from kis_mcp_parameter_grid_search_call_support import build_grid_parameter_combinations
from kis_mcp_parameter_grid_payload_support import build_sample_parameter_grid_payload


def list_full_cartesian_parameter_grid() -> list[dict[str, int]]:
    return build_grid_parameter_combinations(build_sample_parameter_grid_payload())
