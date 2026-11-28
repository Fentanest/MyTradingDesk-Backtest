"""다시계열 코드젠 배선 고정.

여기서 잡고 싶은 회귀는 **조용한** 것들이다. 계열 지표를 주 봉으로도 갱신하면
일봉 이평이 15분마다 한 칸씩 나아가고, 계열 가격을 주 봉에서 읽으면 "코스피
일봉 종가"라 적어놓고 종목 15분봉 종가를 비교한다. 둘 다 코드는 잘 돌고 결과만
틀리므로 생성 코드를 직접 본다.
"""
from __future__ import annotations

from pathlib import Path

import pytest

from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader

TEMPLATE = Path(__file__).resolve().parents[1] / "templates" / "kospi_regime_15m_entry.kis.yaml"


def _generate(interval: str = "15m") -> str:
    schema = StrategyFileLoader.load_schema_with_params(TEMPLATE.read_text(encoding="utf-8"), {})
    generator = LeanCodeGenerator(
        schema,
        CodeGenConfig(market="krx", interval=interval, currency="KRW", data_start_date="2025-10-01"),
    )
    return generator.generate(["005930"], "2026-01-02", "2026-03-31")


def test_generated_code_is_valid_python() -> None:
    import ast

    ast.parse(_generate())


def test_series_indicator_updates_only_on_its_own_series() -> None:
    code = _generate()
    # 계열 블록은 계열 봉(`sbar`)으로 갱신한다.
    assert "for alias in ['kospi_day_ma']:" in code
    assert "self.indicators[symbol][alias].Update(sbar.Time, sprice)" in code
    # 주 봉 갱신 목록에는 계열 지표가 **없어야** 한다.
    primary_update = code.split("for symbol in self.symbols:")[-1]
    assert "'kospi_day_ma'" not in primary_update.split("# === 진입 조건 ===")[0].replace(
        "self.indicators[symbol]['kospi_day_ma'].Current.Value", ""
    )


def test_series_price_reads_the_series_bar_not_the_primary_bar() -> None:
    code = _generate()
    assert "self.series_px[symbol]['kospi_1d']['Close'] > kospi_day_ma" in code


def test_series_prev_values_are_written_in_the_series_block_only() -> None:
    code = _generate()
    series_block, primary_block = code.split("        for symbol in self.symbols:\n            if not data.ContainsKey(symbol):")
    assert "self.prev_values[symbol]['kospi_day_ma']" in series_block
    assert "self.prev_values[symbol]['kospi_day_ma']" not in primary_block


def test_daily_series_is_shifted_past_the_close_for_intraday_base() -> None:
    """미래참조 차단. 일봉 D 를 D 일 장중에 보면 그날 종가를 미리 아는 셈이다."""
    code = _generate("15m")
    assert 'datetime.strptime(cols[0], "%Y%m%d") + timedelta(hours=16)' in code


def test_daily_base_does_not_shift_the_index() -> None:
    """일봉 주 구독에서는 밀지 않는다 — 벤치마크(beta/alpha)가 같은 슬라이스여야 한다."""
    code = _generate("1d")
    assert "timedelta(hours=16)" not in code


INTRADAY_AUX_YAML = """version: "1.0"
metadata:
  name: "일봉 주 구독 + 15분 보조 계열"
  description: "지원 범위 밖 조합"
strategy:
  id: intraday_aux
  category: swing
  indicators:
    - id: sma
      alias: ma15
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: ma15
        series_target: self
        series_timeframe: 15m
  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: ma15
"""


def test_minute_aux_on_daily_base_is_rejected() -> None:
    """일봉 ts 는 날짜 표현(자정), 분봉 ts 는 절대 시각 — 정렬이 성립하지 않는다."""
    schema = StrategyFileLoader.load_schema_with_params(INTRADAY_AUX_YAML, {})
    with pytest.raises(ValueError, match="일봉 이상으로 실행할 때는 분봉 조건을 함께 사용할 수 없습니다"):
        LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="1d", currency="KRW"))


def test_codegen_is_deterministic() -> None:
    """set 순회 순서 때문에 생성 코드 줄 순서가 실행마다 바뀌면 diff 로 회귀를 못 잡는다."""
    first = _generate()
    second = _generate()
    strip = lambda text: "\n".join(line for line in text.splitlines() if "생성일" not in line)
    assert strip(first) == strip(second)


MINUTE_AUX_YAML = """version: "1.0"
metadata:
  name: "60분 레짐 + 5분 진입"
  description: "분봉 보조 계열"
strategy:
  id: mtf_minute_aux
  category: intraday
  indicators:
    - id: sma
      alias: h1_ma
      params:
        period: 20
    - id: sma
      alias: ma_fast
      params:
        period: 5
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: h1_ma
        series_target: self
        series_timeframe: 60m
  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: ma_fast
"""


def _generate_minute_aux() -> str:
    schema = StrategyFileLoader.load_schema_with_params(MINUTE_AUX_YAML, {})
    generator = LeanCodeGenerator(
        schema,
        CodeGenConfig(market="krx", interval="5m", currency="KRW", data_start_date="2026-04-20"),
    )
    return generator.generate(["005930"], "2026-05-04", "2026-06-30")


def test_minute_aux_series_gets_its_own_data_class() -> None:
    """LEAN Symbol 은 (타입, 티커)라 같은 종목의 다른 주기는 타입이 달라야 한다."""
    code = _generate_minute_aux()
    assert "class KRXEquityM60(PythonData):" in code
    assert "minute_60m/{symbol}.csv" in code


def test_minute_aux_preserves_completed_bucket_end_label() -> None:
    """국장 저장/집계 분봉은 끝 라벨이므로 봉 길이를 다시 더하지 않는다."""
    code = _generate_minute_aux()
    import ast

    auxiliary = next(node for node in ast.parse(code).body
                     if isinstance(node, ast.ClassDef) and node.name == "KRXEquityM60")
    time_values = [node.value for node in ast.walk(auxiliary)
                   if isinstance(node, ast.Assign)
                   and any(isinstance(target, ast.Attribute)
                           and isinstance(target.value, ast.Name)
                           and target.value.id == "data" and target.attr == "Time"
                           for target in node.targets)]
    expected = ast.parse('datetime.strptime(cols[0], "%Y%m%d %H:%M")', mode="eval").body
    assert [ast.dump(value) for value in time_values] == [ast.dump(expected)]


def test_index_minute_aux_is_rejected() -> None:
    """지수는 일봉만 수집한다 — 조용히 통과시키면 조건이 영영 거짓이 된다."""
    yaml_text = MINUTE_AUX_YAML.replace("series_target: self", "series_target: kospi")
    schema = StrategyFileLoader.load_schema_with_params(yaml_text, {})
    with pytest.raises(ValueError, match=r"지수 비교 조건\(코스피\)은 일·주·월·년봉만"):
        LeanCodeGenerator(
            schema,
            CodeGenConfig(market="krx", interval="5m", currency="KRW"),
        )


def test_forming_intraday_aux_is_missing_only_at_its_node(monkeypatch, tmp_path) -> None:
    from datetime import datetime

    from test_forming_c2 import evaluate, runtime
    yaml_text = MINUTE_AUX_YAML.replace(
        "series_timeframe: 60m",
        "series_timeframe: 60m\n        candle_reference: forming",
    )
    schema = StrategyFileLoader.load_schema_with_params(yaml_text, {})
    gen = LeanCodeGenerator(schema, CodeGenConfig(market="krx", interval="5m", currency="KRW"))
    gen.generate(["005930"], "2026-05-04", "2026-06-30")
    stub, symbol = runtime(gen, monkeypatch, tmp_path)
    key = gen._series_key('self', '60m')
    stub._forming_inputs[(symbol, key)] = {}
    assert not evaluate(gen, stub, symbol, datetime(2026, 5, 4, 10))
    assert len(stub._forming_missing) == 1
