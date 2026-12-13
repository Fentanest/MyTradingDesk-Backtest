from __future__ import annotations

from pathlib import Path

import pytest

from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import LeanBacktestError
from lean_service_backtest_harness_support import build_backtest_service


@pytest.mark.asyncio
async def test_service_rejects_stage_builder_multi_series_strategy(tmp_path: Path) -> None:
    service = build_backtest_service(tmp_path)
    template_path = Path(__file__).resolve().parents[1] / "templates" / "kospi_daily_breakout_15m_scale_in.kis.yaml"
    request = BacktestRunRequest(
        yaml_content=template_path.read_text(encoding="utf-8"),
        symbols=["005930"],
        start_date="2024-05-01",
        end_date="2024-05-03",
        interval="15m",
        initial_capital=100_000_000,
        mode="vps",
    )

    with pytest.raises(LeanBacktestError) as exc_info:
        await service._perform_backtest("job-unsupported-stage-builder", request)

    message = str(exc_info.value)
    assert "LEAN_TRADING_UNSUPPORTED" in message
    # 다단계(`trading` 스테이지)와 액션·사이징은 아직 Rust 전용이라 여기서 막는다.
    assert "strategy.trading" in message
    # 다시계열은 **더 이상 거부 사유가 아니다** — 코드젠이 보조 계열을 별도
    # 구독으로 싣고 지표·직전값을 그 계열 봉으로만 갱신한다(교차검증 일치).
    # 이 전략이 막히는 건 스테이지 때문이지 계열 때문이 아니다.
    assert "series_target" not in message
    assert "series_timeframe" not in message


@pytest.mark.asyncio
async def test_service_accepts_multi_series_without_stages(tmp_path: Path) -> None:
    """계열만 쓰고 스테이지가 없으면 LEAN 이 받아야 한다.

    종전에는 `series_target` 만 보고 거부했다. 그러면 "코스피 일봉 레짐 +
    종목 분봉 진입" 같은 평범한 전략이 3001 에서 아예 못 돌았다.
    """
    from lean_backend.service import collect_lean_unsupported_strategy_features

    template_path = (
        Path(__file__).resolve().parents[1] / "templates" / "kospi_regime_15m_entry.kis.yaml"
    )
    unsupported = collect_lean_unsupported_strategy_features(
        template_path.read_text(encoding="utf-8")
    )
    assert unsupported == []


def test_lean_refuses_kis_investor_flow_indicators() -> None:
    """수급 지표(외국인·기관·개인 순매수)는 Rust 캔들 재생 전용이다 — LEAN 은 거짓 통과 없이 거절한다."""
    from lean_backend.service import collect_lean_unsupported_strategy_features

    source = """version: "1.0"
metadata: {name: flow}
strategy:
  id: flow
  indicators:
    - {id: foreign_net_buy, alias: flow, params: {period: 3}}
  entry:
    logic: AND
    conditions:
      - {indicator: flow, operator: greater_than, value: 0}
  exit:
    logic: OR
    conditions:
      - {indicator: close, operator: less_than, value: 0}
"""
    assert collect_lean_unsupported_strategy_features(source) == [
        "LEAN_INVESTOR_FLOW_UNSUPPORTED: strategy.indicators.flow"
    ]
