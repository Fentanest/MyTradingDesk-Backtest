"""risk 청산 코드젠 고정.

여기서 잡는 회귀는 **백테스트를 통째로 무의미하게 만드는** 종류다. 빈 exit 을
항상 참으로 대신하면 손절·익절만으로 청산하는 전략이 진입 다음 봉에 전량
청산된다 — 코드는 잘 돌고 숫자만 거짓이다.
"""
from __future__ import annotations

import ast

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

RISK_ONLY = """version: "1.0"
metadata:
  name: "risk 전담 청산"
  description: "청산은 손절·익절·본전이동이 담당한다"
strategy:
  id: risk_only_sample
  category: intraday
  indicators:
    - id: sma
      alias: ma
      params:
        period: 5
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: ma
risk:
  stop_loss:
    enabled: true
    percent: 2.0
  take_profit:
    enabled: true
    percent: 8.0
  break_even:
    enabled: true
    percent: 1.5
"""


def _generate(yaml_text: str = RISK_ONLY, commission: float = 0.00015) -> str:
    schema = StrategyFileLoader.load_schema_with_params(yaml_text, {})
    generator = LeanCodeGenerator(
        schema,
        CodeGenConfig(
            market="krx",
            interval="5m",
            currency="KRW",
            commission_rate=commission,
            data_start_date="2026-05-01",
        ),
    )
    return generator.generate(["005930"], "2026-06-01", "2026-06-30")


def test_generated_code_is_valid_python() -> None:
    ast.parse(_generate())


def test_empty_exit_never_fires() -> None:
    """exit 조건이 없으면 청산은 risk 만 담당한다 — Rust 와 같은 해석.

    종전에는 `price > 0`(항상 참)을 만들어 넣어 **진입 다음 봉마다 전량
    청산**됐다.
    """
    code = _generate()
    assert "exit_signal = False  # 조건 없음" in code
    assert "exit_signal = price > 0" not in code


def test_break_even_is_parsed_and_generated() -> None:
    """스키마에 필드가 없어 YAML 의 `break_even` 이 통째로 버려지고 있었다."""
    schema = StrategyFileLoader.load_schema_with_params(RISK_ONLY, {})
    assert schema.risk.break_even_pct == 1.5
    code = _generate()
    assert "본전 이동 체크" in code
    # Rust `interpreter.rs::break_even` 정의: 고점이 진입가×(1+pct) 도달 후 진입가 이하
    assert "self.break_even_high_prices[symbol] >= entry_px * (1 + 1.5 / 100) and price <= entry_px" in code


def test_entry_anchor_is_the_actual_fill_price() -> None:
    """손절 −2% 는 **실제로 낸 돈** 기준이어야 한다.

    봉 종가로 재면 슬리피지·수수료만큼 손절선이 낮아져 한 봉 늦게 터진다.
    """
    code = _generate()
    assert "def OnOrderEvent(self, order_event):" in code
    assert "self.entry_prices[symbol] = average * (1 + self._commission(symbol))" in code
    # 봉 종가로 잡던 옛 경로가 남아 있으면 안 된다.
    assert "self.entry_prices[symbol] = price" not in code


def test_entry_anchor_uses_average_price_for_partial_fills() -> None:
    """마지막 체결가만 잡으면 나눠 체결됐을 때 기준가가 틀어진다."""
    assert "holding.AveragePrice" in _generate()


def test_peak_stays_close_based() -> None:
    """고점은 종가 기준 — Rust `strategy_peak_price` 도 종가로 갱신한다."""
    code = _generate()
    assert "self.break_even_high_prices[symbol] = price" in code


def test_no_order_event_handler_without_risk() -> None:
    """risk 가 없으면 진입 기준가를 쓸 데가 없다 — 코드를 붙이지 않는다."""
    no_risk = RISK_ONLY.split("risk:")[0] + """  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: ma
"""
    assert "def OnOrderEvent" not in _generate(no_risk)


def test_commission_rate_flows_into_the_anchor() -> None:
    code = _generate(commission=0.001)
    assert "average * (1 + self._commission(symbol))" in code
    assert 'get(getattr(symbol, "Value", symbol), 0.001)' in code


def test_break_even_close_peak_is_separate_from_trailing_fill_peak() -> None:
    """Opus r1: fill 1001 must not arm BE(0%) while closed-bar peak stays 1000."""
    import textwrap
    from types import SimpleNamespace

    import yaml

    for trailing in (False, True):
        document = {"version": "1.2", "metadata": {"name": "BE peak regression"},
                    "strategy": {"id": "be_peak", "indicators": [],
                                 "entry": {"logic": "AND", "conditions": [
                                     {"indicator": "close", "operator": "greater_than", "value": 0}]}},
                    "risk": {"break_even": {"enabled": True, "percent": 0}}}
        if trailing:
            document["risk"]["trailing_stop"] = {"enabled": True, "percent": 5}
        schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document))
        generator = LeanCodeGenerator(schema, CodeGenConfig(commission_rate=0, slippage=0.001))
        stub = SimpleNamespace(indicators={"S": {}}, Portfolio={"S": SimpleNamespace(Quantity=10, AveragePrice=1001)}, _commission=lambda _symbol: 0)
        init, checks, updates = generator._generate_risk_management()
        local = {"self": stub, "symbol": "S", "price": 1000, "holdings": 10, "exit_signal": False}
        exec(textwrap.dedent(init), local)
        namespace = {"OrderStatus": SimpleNamespace(Filled="Filled")}
        exec(textwrap.dedent(generator._generate_order_event_handler()), namespace)
        namespace["OnOrderEvent"](stub, SimpleNamespace(Status="Filled", Symbol="S", FillPrice=1001))
        exec(textwrap.dedent(updates), local)
        exec(textwrap.dedent(checks), local)
        assert not local["exit_signal"], "BE must wait for the CLOSE peak to reach the fill-based entry anchor"
        if trailing:
            assert stub.high_prices["S"] == 1001, "Trailing protection must retain the fill peak"


def test_trailing_protection_executes_ondata_with_auto_sell_false():
    """L1: execute the whole generated OnData so moving protection under auto_sell fails."""
    import math
    from datetime import UTC, datetime, timezone
    from types import SimpleNamespace

    import yaml
    from kis_backtest.core.risk_policy import resolve_policy

    document = {"version": "1.2", "metadata": {"name": "L1"},
                "strategy": {"id": "l1", "indicators": [], "entry": {"conditions": [
                    {"indicator": "close", "operator": "greater_than", "value": 0}]}},
                "risk": {"trailing_stop": {"enabled": True, "percent": 5}}}
    schema = StrategyFileLoader.load_schema_from_string(yaml.safe_dump(document))
    schema.risk.policy = resolve_policy(document, {"auto_sell": False})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1m"))
    algorithm = next(n for n in ast.parse(gen.generate(["S"], "2026-09-04", "2026-09-04")).body
                     if isinstance(n, ast.ClassDef) and n.name == "Algorithm")
    ondata = next(n for n in algorithm.body if isinstance(n, ast.FunctionDef) and n.name == "OnData")
    scope = {"math": math, "datetime": datetime, "timezone": timezone}
    exec(compile(ast.Module(body=[ondata], type_ignores=[]), "<generated OnData>", "exec"), scope)

    class Portfolio(dict):
        TotalPortfolioValue = 1000

    class Slice(dict):
        def ContainsKey(self, symbol):
            return symbol in self

    exits = []
    stub = SimpleNamespace(symbols=["S"], high_prices={"S": 110},
                           Securities={"S": SimpleNamespace(SetMarketPrice=lambda _: None)},
                           Portfolio=Portfolio(S=SimpleNamespace(Quantity=10)),
                           indicators={"S": {}}, prev_values={"S": {}}, _bar_equity=[],
                           signal_start=datetime(2026, 9, 4), IsWarmingUp=False,
                           UtcTime=datetime(2026, 9, 4, 0, 2),
                           _priority_exit_reason=lambda *_: None,
                           Liquidate=lambda symbol, tag: exits.append((symbol, tag)))
    bar = SimpleNamespace(Time=datetime(2026, 9, 4, 9, 2), Open=104, High=104, Low=104, Close=104, Volume=1000)
    scope["OnData"](stub, Slice(S=bar))
    assert exits == [("S", "PROTECT_TRAIL")]
    # 봉 단위 equity 는 모호하지 않은 UTC epoch 로 기록된다(11월 US 폴백 01:xx 두 번 구분용).
    assert stub._bar_equity == [(int(datetime(2026, 9, 4, 0, 2, tzinfo=UTC).timestamp()), 1000.0)]
