"""BT #146: generated LEAN bar-equity epoch accepts aware and naive UtcTime."""
import ast
import math
from datetime import UTC, datetime, timedelta, timezone
from types import SimpleNamespace

import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader


def test_generated_bar_equity_epoch_uses_utc_baseline_for_aware_and_naive_utctime():
    document = {
        "version": "1.2",
        "metadata": {"name": "utc baseline"},
        "strategy": {
            "id": "utc_baseline",
            "indicators": [],
            "entry": {"logic": "AND", "conditions": [
                {"indicator": "close", "operator": "greater_than", "value": 0}]},
        },
    }
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1d"))
    code = gen.generate(["S"], "2026-09-04", "2026-09-04")
    ast.parse(code)
    compile(code, "<generated utc baseline>", "exec")
    assert "datetime(1970, 1, 1, tzinfo=timezone.utc)" in code
    assert "(self.UtcTime - datetime(1970, 1, 1))" not in code

    algorithm = next(n for n in ast.parse(code).body
                     if isinstance(n, ast.ClassDef) and n.name == "Algorithm")
    ondata = next(n for n in algorithm.body
                  if isinstance(n, ast.FunctionDef) and n.name == "OnData")
    scope = {"math": math, "datetime": datetime, "timezone": timezone, "timedelta": timedelta}
    exec(compile(ast.Module(body=[ondata], type_ignores=[]), "<OnData>", "exec"), scope)

    class Portfolio(dict):
        TotalPortfolioValue = 1000.0

    class Slice(dict):
        def ContainsKey(self, symbol):
            return symbol in self

    bar = SimpleNamespace(Time=datetime(2026, 9, 4, 9, 2), Open=104, High=104,
                          Low=104, Close=104, Volume=1000)
    expected = int(datetime(2026, 9, 4, 0, 2, tzinfo=UTC).timestamp())
    for utc_time in (
        datetime(2026, 9, 4, 0, 2, tzinfo=UTC),
        datetime(2026, 9, 4, 0, 2),
        datetime(2026, 9, 4, 9, 2, tzinfo=timezone(timedelta(hours=9))),
    ):
        stub = SimpleNamespace(
            symbols=["S"], Securities={"S": SimpleNamespace(SetMarketPrice=lambda _: None)},
            Portfolio=Portfolio(S=SimpleNamespace(Quantity=10)),
            indicators={"S": {}}, prev_values={"S": {}}, _bar_equity=[],
            signal_start=datetime(2026, 9, 4), IsWarmingUp=False, UtcTime=utc_time,
            _priority_exit_reason=lambda *_: None,
            Liquidate=lambda symbol, tag: None,
        )
        scope["OnData"](stub, Slice(S=bar))
        assert stub._bar_equity == [(expected, 1000.0)]
