"""다시계열 피연산자가 **파서 3계층을 모두 통과**하는지 지킨다.

`series_target`/`series_timeframe`/`candle_offset_bars` 는 세 곳을 거친다:
  1. `file/schema.py` `ConditionConfig`  — YAML 을 읽는 층
  2. `core/converters.py` `_convert_yaml_condition` — 스키마 변환
  3. `core/schema.py` `ConditionSchema`  — 코드젠이 보는 층

어느 하나만 빠져도 **파싱은 성공하는데 값이 조용히 사라진다.** 실제로 세
계층 모두 필드가 없어 `series_timeframe: 15m` 를 적어도 기본 주기로 평가됐고,
그런 전략은 게이트웨이가 Rust 로만 라우팅했다. 여기가 뚫리면 그 상태로 돌아간다.
"""
from __future__ import annotations

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

MULTISERIES_YAML = """version: "1.0"
metadata:
  name: "다시계열 배선 테스트"
strategy:
  id: multiseries_threading
  category: intraday
  indicators:
    - id: sma
      alias: kospi_ma
      params: { period: 20 }
    - id: sma
      alias: ma15
      params: { period: 20 }
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: kospi_ma
        series_target: kospi
        series_timeframe: 1d
      - indicator: close
        operator: greater_than
        compare_to: ma15
        series_target: self
        series_timeframe: 15m
        candle_offset_bars: 2
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        compare_to: ma15
        series_target: self
        series_timeframe: 15m
"""


def _generator() -> LeanCodeGenerator:
    schema = StrategyFileLoader.load_schema_with_params(MULTISERIES_YAML, {})
    return LeanCodeGenerator(schema, config=CodeGenConfig(market="krx", interval="15m"))


def test_series_refs_survive_all_parser_layers() -> None:
    refs = _generator()._collect_series_refs()
    assert ("kospi", "1d") in refs, "다른 종목 계열이 코드젠까지 오지 않았다"
    assert ("self", "15m") in refs, "자기 종목 다른 주기가 코드젠까지 오지 않았다"


def test_candle_offset_survives_all_parser_layers() -> None:
    # 직전 1개만 들고 있던 종전 코드젠으로는 표현할 수 없던 값이다.
    assert _generator()._max_candle_offset() == 2


def test_module_level_collector_is_shared_by_codegen_and_data_prep() -> None:
    """코드젠과 데이터 준비가 **같은 수집기**를 봐야 한다.

    둘이 따로 판단하면 "코드는 코스피 일봉을 읽는데 워크스페이스엔 그 CSV 가
    없다" 같은 어긋남이 생기고, 조건이 조용히 거짓이 되어 결과가 왜곡된다.
    """
    from kis_backtest.codegen.generator import collect_series_refs

    schema = StrategyFileLoader.load_schema_with_params(MULTISERIES_YAML, {})
    module_refs = collect_series_refs(schema)
    method_refs = _generator()._collect_series_refs()
    assert module_refs == method_refs
    assert ("kospi", "1d") in module_refs


def test_indicator_series_mapping_binds_each_alias_to_its_series() -> None:
    """지표마다 보는 계열이 다르다 — 갱신할 봉을 정하려면 이 매핑이 있어야 한다."""
    from kis_backtest.codegen.generator import collect_indicator_series

    schema = StrategyFileLoader.load_schema_with_params(MULTISERIES_YAML, {})
    mapping = collect_indicator_series(schema)
    assert mapping["kospi_ma"] == ("kospi", "1d")
    assert mapping["ma15"] == ("self", "15m")


def test_conflicting_series_for_one_alias_is_rejected() -> None:
    """한 alias 를 서로 다른 계열로 참조하면 표현할 수 없다.

    조용히 하나를 고르면 나머지 조건이 **엉뚱한 봉**으로 평가돼 결과가
    조용히 틀린다. 명시적으로 막아야 한다.
    """
    import pytest

    from kis_backtest.codegen.generator import collect_indicator_series

    conflicting = MULTISERIES_YAML.replace(
        """      - indicator: close
        operator: less_than
        compare_to: ma15
        series_target: self
        series_timeframe: 15m""",
        """      - indicator: close
        operator: less_than
        compare_to: ma15
        series_target: self
        series_timeframe: 1d""",
    )
    schema = StrategyFileLoader.load_schema_with_params(conflicting, {})
    with pytest.raises(ValueError, match="같은 지표가 서로 다른 종목 또는 주기의 조건에 사용됐습니다"):
        collect_indicator_series(schema)
