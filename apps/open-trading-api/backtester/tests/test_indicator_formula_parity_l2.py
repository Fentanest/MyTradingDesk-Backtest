"""L2 #76 S1: BT LEAN indicator formulas match the Rust core / WTS contract."""
from __future__ import annotations

import textwrap

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.core.indicator import INDICATOR_REGISTRY
from kis_backtest.file.loader import StrategyFileLoader

# Shared 40-bar vector; reference matches Rust indicator_tests.rs::golden_vectors_bt_wts_formula_parity.
def _closes() -> list[float]:
    return [100.0 + i * 0.75 + ((i % 7) - 3) * 1.4 for i in range(40)]


def _reference_vol(close: list[float], i: int, period: int = 10) -> float:
    rets = [(close[j] / close[j - 1] - 1.0) * 100.0 for j in range(1, len(close))]
    w = rets[i - period:i]
    mean = sum(w) / period
    return (sum((x - mean) ** 2 for x in w) / period) ** 0.5


YAML = '''version: "1.0"
metadata:
  name: vol parity
strategy:
  id: vol_parity
  category: swing
  indicators:
    - id: volatility_ind
      alias: vol_1
      params: {period: 10}
  entry:
    logic: AND
    conditions:
      - indicator: vol_1
        operator: greater_than
        compare_to: 2
  exit:
    logic: OR
    conditions:
      - indicator: vol_1
        operator: less_than
        compare_to: 1
'''


def _code() -> str:
    schema = StrategyFileLoader.load_schema_with_params(YAML, {})
    return LeanCodeGenerator(
        schema, CodeGenConfig(market="krx", interval="1d", currency="KRW")
    ).generate(["005930"], "2026-01-01", "2026-03-31")


def test_atr_wilders_and_keltner_exponential_templates() -> None:
    assert "MovingAverageType.Wilders" in INDICATOR_REGISTRY["atr"].init_template
    assert "MovingAverageType.Exponential" in INDICATOR_REGISTRY["keltner"].init_template


def test_volatility_ind_codegen_matches_rust_formula() -> None:
    code = _code()
    assert "(price / prev_price - 1.0) * 100.0" in code
    assert "len(buf) >= 10:" in code
    assert "statistics.pstdev(buf)" in code
    assert "statistics.stdev(buf)" not in code

    lines = code.split("\n")
    start = next(i for i, l in enumerate(lines) if l.strip() == "if prev_price > 0:")
    block = lines[start:start + 12]  # if / else chain emitted for volatility_ind
    assert block[-1].strip() == "self.indicators[symbol]['vol_1'] = 0"
    src = textwrap.dedent("\n".join(block))

    close = _closes()
    indicators = {"005930": {"vol_1_returns": [], "vol_1_period": 10}}
    results = {}
    for i in range(1, len(close)):
        ns = {
            "self": type("S", (), {"indicators": indicators})(),
            "symbol": "005930",
            "price": close[i],
            "prev_price": close[i - 1],
            "__builtins__": __builtins__,
        }
        exec(src, ns)  # noqa: S102 - generated strategy snippet under test
        results[i] = indicators["005930"].get("vol_1")
    for i in (10, 39):
        assert abs(results[i] - _reference_vol(close, i)) < 1e-9
    # before a full period window the value stays at the 0 default
    assert results[9] == 0
