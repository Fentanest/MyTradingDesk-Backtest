"""Execute the generated primary readers with the CSV contract of both stores."""
from __future__ import annotations

import ast
from datetime import datetime
from types import SimpleNamespace

import pytest

from lean_codegen_test_support import build_generator


@pytest.mark.parametrize("market,class_name,store", [("krx", "KRXEquity", "krx"), ("us", "USEquity", "usa")])
@pytest.mark.parametrize("interval,label,expected", [
    ("1d", "20261001", datetime(2026, 10, 1)),
    ("5m", "20261001 09:35", datetime(2026, 10, 1, 9, 35)),
])
def test_generated_equity_reader(market, class_name, store, interval, label, expected):
    generator = build_generator(interval)
    generator.config.market = market
    generator.config.currency = "USD" if market == "us" else "KRW"
    symbol = "AAPL" if market == "us" else "005930"
    code = generator.generate([symbol], "2026-10-01", "2026-10-02", 100_000)
    tree = ast.parse(code)
    primary = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == class_name)
    namespace = {
        "PythonData": type("PythonData", (dict,), {}),
        "datetime": datetime,
        "SubscriptionDataSource": lambda *args: args,
        "SubscriptionTransportMedium": SimpleNamespace(LocalFile="local"),
        "FileFormat": SimpleNamespace(Csv="csv"),
    }
    exec(compile(ast.Module(body=[primary], type_ignores=[]), "<generated-reader>", "exec"), namespace)
    reader = namespace[class_name]()
    config = SimpleNamespace(Symbol=SimpleNamespace(Value=symbol))
    frequency = "daily" if interval == "1d" else "minute"
    assert reader.GetSource(config, expected, False) == (
        f"/Data/equity/{store}/{frequency}/{symbol.lower()}.csv", "local", "csv",
    )
    bar = reader.Reader(config, f"{label},101,105,99,103,42", expected, False)
    assert bar.Symbol is config.Symbol
    assert bar.Time == expected  # no new shift of daily dates or minute end labels
    assert bar.Value == 103
    assert dict(bar) == dict(Open=101, High=105, Low=99, Close=103, Volume=42)
    assert reader.Reader(config, "", expected, False) is None
    assert reader.Reader(config, f"{label},bad", expected, False) is None
    assert f"self.AddData({class_name}," in code
