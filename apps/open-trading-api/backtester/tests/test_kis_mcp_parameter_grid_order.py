from __future__ import annotations

from kis_mcp_parameter_grid_test_support import list_full_cartesian_parameter_grid


def test_build_parameter_combinations_grid_orders_full_cartesian_product() -> None:
    grid = list_full_cartesian_parameter_grid()

    assert grid == [
        {"fast": 5, "slow": 20},
        {"fast": 5, "slow": 30},
        {"fast": 10, "slow": 20},
        {"fast": 10, "slow": 30},
        {"fast": 15, "slow": 20},
        {"fast": 15, "slow": 30},
    ]
