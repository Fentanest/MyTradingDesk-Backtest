from __future__ import annotations

from pathlib import Path

from lean_service_benchmark_curve_test_support import load_normalized_benchmark_curve


def test_load_benchmark_curve_normalizes_percent(tmp_path: Path) -> None:
    curve = load_normalized_benchmark_curve(tmp_path)

    assert curve == {
        "2024-05-01": 0.0,
        "2024-05-02": round(((2625 - 2610) / 2610) * 100, 4),
        "2024-05-03": round(((2635 - 2610) / 2610) * 100, 4),
    }
