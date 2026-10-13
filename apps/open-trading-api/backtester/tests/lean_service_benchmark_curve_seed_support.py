from __future__ import annotations

from pathlib import Path


def write_sample_benchmark_csv(tmp_path: Path) -> Path:
    csv_path = tmp_path / "kospi.csv"
    csv_path.write_text(
        "\n".join(
            [
                "20240501,2600,2620,2590,2610,0",
                "20240502,2610,2630,2605,2625,0",
                "20240503,2625,2640,2620,2635,0",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return csv_path
