from __future__ import annotations

from pathlib import Path

from lean_service_symbol_properties_test_support import (
    append_symbol_properties_with_duplicate_rows,
)


def test_append_krx_symbol_properties_rewrites_duplicates(tmp_path: Path) -> None:
    added, lines = append_symbol_properties_with_duplicate_rows(tmp_path)
    assert added == 1
    assert lines[0].startswith("usa,aapl")
    assert sum(1 for line in lines if line.startswith("krx,200030,")) == 1
    assert sum(1 for line in lines if line.startswith("krx,005930,")) == 1
