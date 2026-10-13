from __future__ import annotations

from pathlib import Path

from lean_service_symbol_properties_test_support import (
    parse_master_bytes_and_append_symbol_properties,
)


def test_parse_krx_master_bytes_and_append_symbol_properties(tmp_path: Path) -> None:
    symbols, added, added_again, contents = parse_master_bytes_and_append_symbol_properties(tmp_path)
    assert symbols == [{"code": "005930", "name": "삼성전자", "exchange": "kospi"}]
    assert added == 1
    assert added_again == 0
    assert "krx,005930,equity,삼성전자,KRW,1,1,1,005930,1,1,1" in contents
