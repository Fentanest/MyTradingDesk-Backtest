"""Lean-free parameter grid utilities for MCP optimization."""

from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal
from itertools import product
import random
from typing import Any, Dict, List, Literal, Optional, Sequence


SearchType = Literal["grid", "random"]


def _decimal(value: float) -> Decimal:
    return Decimal(str(value))


def _normalize_numeric(value: Decimal) -> int | float:
    if value == value.to_integral_value():
        return int(value)
    return float(value)


@dataclass(frozen=True)
class ParameterSpec:
    """Single optimization parameter definition."""

    name: str
    min_value: float
    max_value: float
    step: float

    def __post_init__(self) -> None:
        if not self.name or not self.name.strip():
            raise ValueError("파라미터 이름은 비어 있을 수 없습니다.")
        if self.step <= 0:
            raise ValueError(f"파라미터 '{self.name}'의 step은 0보다 커야 합니다.")
        if self.max_value < self.min_value:
            raise ValueError(f"파라미터 '{self.name}'의 max는 min보다 크거나 같아야 합니다.")

    @classmethod
    def from_dict(cls, raw: Dict[str, Any]) -> "ParameterSpec":
        try:
            name = str(raw["name"]).strip()
            min_value = float(raw["min"])
            max_value = float(raw["max"])
            step = float(raw["step"])
        except KeyError as exc:
            raise ValueError(f"필수 파라미터 키 누락: {exc}") from exc
        except (TypeError, ValueError) as exc:
            raise ValueError(f"파라미터 스펙 형식 오류: {raw}") from exc

        return cls(
            name=name,
            min_value=min_value,
            max_value=max_value,
            step=step,
        )

    def values(self) -> List[int | float]:
        minimum = _decimal(self.min_value)
        maximum = _decimal(self.max_value)
        step = _decimal(self.step)

        values: List[int | float] = []
        current = minimum
        guard = 0

        while current <= maximum:
            values.append(_normalize_numeric(current))
            current += step
            guard += 1
            if guard > 100_000:
                raise ValueError(f"파라미터 '{self.name}' 범위가 비정상적으로 큽니다.")

        if not values:
            raise ValueError(f"파라미터 '{self.name}'에서 생성된 값이 없습니다.")

        return values

    def __len__(self) -> int:
        return len(self.values())


def _grid_size(specs: Sequence[ParameterSpec]) -> int:
    total = 1
    for spec in specs:
        total *= len(spec.values())
    return total


def _all_combinations(specs: Sequence[ParameterSpec]) -> List[Dict[str, Any]]:
    if not specs:
        return []

    names = [spec.name for spec in specs]
    value_sets = [spec.values() for spec in specs]
    return [dict(zip(names, combo)) for combo in product(*value_sets)]


def _combination_by_index(specs: Sequence[ParameterSpec], index: int) -> Dict[str, Any]:
    result: Dict[str, Any] = {}
    remaining = index

    for spec in reversed(specs):
        values = spec.values()
        value_index = remaining % len(values)
        result[spec.name] = values[value_index]
        remaining //= len(values)

    return {spec.name: result[spec.name] for spec in specs}


def build_parameter_combinations(
    parameters: Sequence[Dict[str, Any]],
    search_type: SearchType = "grid",
    max_samples: int = 20,
    seed: Optional[int] = None,
) -> List[Dict[str, Any]]:
    """Build optimization combinations without importing the legacy Lean stack."""

    specs = [ParameterSpec.from_dict(item) for item in parameters]
    if not specs:
        return []

    if search_type not in {"grid", "random"}:
        raise ValueError(f"지원하지 않는 search_type: {search_type}")

    if search_type == "grid":
        return _all_combinations(specs)

    if max_samples <= 0:
        raise ValueError("random search의 max_samples는 1 이상이어야 합니다.")

    rng = random.Random(seed)
    total = _grid_size(specs)

    if max_samples >= total:
        combinations = _all_combinations(specs)
        rng.shuffle(combinations)
        return combinations

    if total > 10_000:
        indices = rng.sample(range(total), max_samples)
        return [_combination_by_index(specs, index) for index in indices]

    combinations = _all_combinations(specs)
    return rng.sample(combinations, max_samples)
