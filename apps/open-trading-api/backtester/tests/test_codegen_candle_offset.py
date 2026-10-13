"""`candle_reference` / `candle_offset_bars` 코드젠 고정.

Rust `graph_runtime::interpreter::condition_cursor_index` 와 **같은 규칙**이어야
한다. 어긋나면 같은 전략이 두 엔진에서 다른 봉을 보고, 결과만 다르게 나온다.
"""
from __future__ import annotations

import ast

import pytest

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

BASE = """version: "1.0"
metadata:
  name: "offset 표본"
  description: "테스트용"
strategy:
  id: offset_sample
  category: intraday
  indicators:
    - id: sma
      alias: ma_fast
      params:
        period: 5
    - id: sma
      alias: ma_slow
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: ma_fast
        operator: cross_above
        compare_to: ma_slow
{entry_scope}
  exit:
    logic: OR
    conditions:
      - indicator: ma_fast
        operator: less_than
        compare_to: ma_slow
{exit_scope}
"""

OFFSET_SCOPE = """        candle_reference: closed_offset
        candle_offset_bars: 3
"""
LAST_CLOSED_SCOPE = """        candle_reference: last_closed
"""


def _generate(entry_scope: str = "", exit_scope: str = "") -> str:
    yaml_text = BASE.format(entry_scope=entry_scope, exit_scope=exit_scope)
    schema = StrategyFileLoader.load_schema_with_params(yaml_text, {})
    generator = LeanCodeGenerator(
        schema,
        CodeGenConfig(market="krx", interval="15m", currency="KRW", data_start_date="2025-12-01"),
    )
    return generator.generate(["005930"], "2026-01-02", "2026-03-31")


def test_generated_code_is_valid_python() -> None:
    ast.parse(_generate(OFFSET_SCOPE, OFFSET_SCOPE))


def test_last_closed_emits_no_history_machinery() -> None:
    """`forming`/`last_closed` 는 백테스트에서 현재 봉이다 — Rust 와 같다.

    저장된 것은 마감된 봉뿐이라 "형성 중"이라는 상태가 없다. 여기에 기계장치를
    붙이면 있지도 않은 봉 내부 경로를 지어내는 셈이 된다.
    """
    code = _generate(LAST_CLOSED_SCOPE, LAST_CLOSED_SCOPE)
    assert "_bar_ago" not in code
    assert "value_history" not in code
    # offset 없는 판과 동일해야 한다(생성일 줄만 제외).
    plain = _generate()
    strip = lambda text: "\n".join(l for l in text.splitlines() if "생성일" not in l)
    assert strip(code) == strip(plain)


def test_offset_shifts_both_operands() -> None:
    """한쪽만 밀면 조건 의미가 통째로 바뀐다."""
    code = _generate(OFFSET_SCOPE, OFFSET_SCOPE)
    assert "exit_l = self._bar_ago(symbol, 'ma_fast', 3)" in code
    assert "exit_r = self._bar_ago(symbol, 'ma_slow', 3)" in code


def test_cross_at_offset_looks_one_bar_further_back() -> None:
    """Rust 는 커서 `index` 에서 `left[index-1]` 을 본다 — 직전도 함께 밀린다."""
    code = _generate(OFFSET_SCOPE)
    assert "entry_l = self._bar_ago(symbol, 'ma_fast', 3)" in code
    assert "entry_pl = self._bar_ago(symbol, 'ma_fast', 4)" in code
    assert "entry_r = self._bar_ago(symbol, 'ma_slow', 3)" in code
    assert "entry_pr = self._bar_ago(symbol, 'ma_slow', 4)" in code


def test_missing_history_fails_closed() -> None:
    """이력이 모자라면 조건은 거짓 — Rust `checked_sub` 실패와 같다.

    NaN 비교에 기대지 않는다: NaN 은 `!=` 에서 참이 되어 없는 신호가 잡힌다.
    """
    code = _generate(OFFSET_SCOPE, OFFSET_SCOPE)
    assert "entry_l is not None" in code
    assert "exit_l is not None" in code


def test_history_depth_covers_the_deepest_lookback() -> None:
    code = _generate(OFFSET_SCOPE)
    # 교차가 offset+1 까지 보므로 4봉 전이 필요하다 → maxlen 5
    assert "deque(maxlen=5)" in code


def test_history_is_appended_once_per_bar() -> None:
    code = _generate(OFFSET_SCOPE, OFFSET_SCOPE)
    assert code.count("self._push_history(symbol, 'ma_fast'") == 1
    assert code.count("self._push_history(symbol, 'ma_slow'") == 1


@pytest.mark.parametrize(
    "reference,offset,expected",
    [
        ("closed_offset", 3, 3),
        ("closed_offset", 1, 1),
        # Rust 는 `>= 1.0` 으로 거르고 없으면 1 — 0/누락은 1로 본다.
        ("closed_offset", 0, 1),
        ("closed_offset", None, 1),
        ("last_closed", 5, 0),
        ("forming", 5, 0),
        (None, 5, 0),
    ],
)
def test_offset_resolution_matches_rust(reference, offset, expected) -> None:
    class _Cond:
        candle_reference = reference
        candle_offset_bars = offset

    assert LeanCodeGenerator._condition_offset(_Cond()) == expected
