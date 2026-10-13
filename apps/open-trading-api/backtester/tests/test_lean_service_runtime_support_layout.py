from __future__ import annotations

from pathlib import Path

from lean_service_runtime_layout_test_support import build_runtime_support_layout


def test_ensure_runtime_support_files_creates_minimum_layout(tmp_path: Path) -> None:
    runtime_dir = build_runtime_support_layout(tmp_path)

    interest_rate = runtime_dir / "alternative" / "interest-rate" / "usa" / "interest-rate.csv"
    assert interest_rate.exists()
    assert interest_rate.read_text(encoding="utf-8").startswith("DATE,PCREDIT8")
    assert (runtime_dir / "equity" / "usa" / "map_files").is_dir()
    assert (runtime_dir / "equity" / "usa" / "factor_files").is_dir()
    assert (runtime_dir / "equity" / "krx" / "map_files").is_dir()
    assert (runtime_dir / "equity" / "krx" / "factor_files").is_dir()
