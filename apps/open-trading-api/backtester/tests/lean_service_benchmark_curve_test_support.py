from __future__ import annotations

from pathlib import Path

from lean_service_benchmark_curve_seed_support import write_sample_benchmark_csv
from lean_service_service_builder_support import build_test_service


def load_normalized_benchmark_curve(tmp_path: Path) -> dict[str, float]:
    service = build_test_service(tmp_path, gateway=object())
    csv_path = write_sample_benchmark_csv(tmp_path)
    return service._load_benchmark_curve(csv_path, "2024-05-01", "2024-05-03")
