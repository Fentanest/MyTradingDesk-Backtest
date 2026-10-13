from __future__ import annotations

from pathlib import Path

from lean_backend.service import append_krx_symbol_properties


def append_symbol_properties_with_duplicate_rows(tmp_path: Path):
    path = tmp_path / "symbol-properties-database.csv"
    path.write_text(
        "\n".join(
            [
                "usa,aapl,equity,Apple Inc,USD,1,1,1,AAPL,1,1,1",
                "krx,200030,equity,중복1,KRW,1,1,1,200030,1,1,1",
                "krx,200030,equity,중복2,KRW,1,1,1,200030,1,1,1",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    added = append_krx_symbol_properties(
        path,
        [
            {"code": "200030", "name": "새이름", "exchange": "stock"},
            {"code": "005930", "name": "삼성전자", "exchange": "stock"},
            {"code": "005930", "name": "삼성전자중복", "exchange": "etf"},
        ],
    )

    return added, path.read_text(encoding="utf-8").splitlines()
