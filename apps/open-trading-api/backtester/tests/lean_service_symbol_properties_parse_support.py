from __future__ import annotations

from pathlib import Path

from lean_backend.service import (
    append_krx_symbol_properties,
    parse_krx_master_bytes,
)


def parse_master_bytes_and_append_symbol_properties(tmp_path: Path):
    name_bytes = "삼성전자".encode("euc-kr")
    master_line = b"0005930  " + b" " * 12 + name_bytes + b" " * (40 - len(name_bytes))
    symbols = parse_krx_master_bytes(master_line + b"\n", "kospi")

    props_path = tmp_path / "symbol-properties-database.csv"
    props_path.write_text("usa,AAPL,equity,Apple Inc,USD,1,0.01,1,AAPL,1,1,1\n", encoding="utf-8")
    added = append_krx_symbol_properties(props_path, symbols)
    added_again = append_krx_symbol_properties(props_path, symbols)

    return symbols, added, added_again, props_path.read_text(encoding="utf-8")
