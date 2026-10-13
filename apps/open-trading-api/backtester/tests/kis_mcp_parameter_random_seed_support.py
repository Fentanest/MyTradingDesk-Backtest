from __future__ import annotations

from kis_mcp_parameter_random_search_call_support import build_seeded_random_parameter_combinations
from kis_mcp_parameter_grid_payload_support import build_sample_parameter_grid_payload


def sample_seeded_random_parameter_grid() -> tuple[list[dict[str, int]], list[dict[str, int]]]:
    params = build_sample_parameter_grid_payload()
    sample_a = build_seeded_random_parameter_combinations(params)
    sample_b = build_seeded_random_parameter_combinations(params)
    return sample_a, sample_b
