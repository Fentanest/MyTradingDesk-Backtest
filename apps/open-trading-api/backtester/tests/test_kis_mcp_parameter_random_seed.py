from __future__ import annotations

from kis_mcp_parameter_grid_test_support import sample_seeded_random_parameter_grid


def test_build_parameter_combinations_random_is_seeded_and_unique() -> None:
    sample_a, sample_b = sample_seeded_random_parameter_grid()

    assert sample_a == sample_b
    assert len(sample_a) == 3
    assert len({tuple(sorted(item.items())) for item in sample_a}) == 3
