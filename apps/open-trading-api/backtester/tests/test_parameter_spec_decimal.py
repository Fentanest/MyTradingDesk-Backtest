"""PY-035: ParameterSpec uses one canonical Decimal implementation and validates."""

from __future__ import annotations

import pytest
from kis_backtest.lean.optimizer import ParameterSpec as OptimizerParameterSpec
from kis_mcp.parameter_grid import ParameterSpec


def test_optimizer_reexports_the_canonical_parameter_spec() -> None:
    assert OptimizerParameterSpec is ParameterSpec


def test_values_are_exact_decimal_without_float_drift() -> None:
    assert ParameterSpec("alpha", 0.1, 0.3, 0.1).values() == [0.1, 0.2, 0.3]

    rate = ParameterSpec("rate", 0.0, 1.0, 0.01).values()
    assert len(rate) == 101
    assert rate[-1] == 1
    assert rate[29] == 0.29

    fine = ParameterSpec("fine", 0.0, 0.3, 0.0001).values()
    assert len(fine) == 3001
    assert fine[-1] == 0.3

    fine7 = ParameterSpec("fine7", 0.0, 0.0007, 0.0000007).values()
    assert len(fine7) == 1001
    assert fine7[1] == 0.0000007
    assert fine7[-1] == 0.0007


def test_micro_step_above_guard_raises_instead_of_looping() -> None:
    with pytest.raises(ValueError, match="범위가 비정상적으로 큽니다"):
        ParameterSpec("fine7", 0.0, 0.7, 0.0000007).values()


def test_100k_guard_raises_for_huge_range() -> None:
    with pytest.raises(ValueError, match="범위가 비정상적으로 큽니다"):
        ParameterSpec("huge", 0, 100_001, 1).values()


def test_len_matches_values() -> None:
    spec = ParameterSpec("count", 1, 5, 1)
    assert len(spec) == len(spec.values()) == 5


@pytest.mark.parametrize(
    "kwargs",
    [
        {"name": "zero", "min_value": 0, "max_value": 10, "step": 0},
        {"name": "negative", "min_value": 0, "max_value": 10, "step": -1},
        {"name": "reversed", "min_value": 10, "max_value": 0, "step": 1},
        {"name": " ", "min_value": 0, "max_value": 10, "step": 1},
    ],
)
def test_invalid_spec_raises_value_error(kwargs: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        ParameterSpec(**kwargs)
