from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_domestic_request_support import build_domestic_daily_request


@pytest.mark.asyncio
async def test_service_perform_backtest_daily_returns_metrics_payload(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    service = build_backtest_service(tmp_path)
    request = build_domestic_daily_request()
    patch_successful_backtest(service, monkeypatch)

    result = await service._perform_backtest("job-daily", request)

    assert result["engine"] == "lean"
    assert result["strategy_name"]
    assert result["interval"] == "1d"
    assert result["final_capital"] == 112_000_000
    assert result["net_profit"] == 12_000_000
    assert result["net_profit_percent"] == 12.0
    assert result["metrics"]["basic"]["start_equity"] == 100_000_000
    assert result["metrics"]["basic"]["end_equity"] == 112_000_000
    assert result["equity_curve"]["2024-05-03"] == result["final_capital"]
    # 표면 지표(basic/risk/volatility)는 **공통 정의(shared)** 값이다 — LEAN
    # 자체 통계는 워밍업 포함 기간·다운샘플 곡선이라 왜곡본이고, 원천에서
    # 덮어써야 UI·게이트웨이 등 소비자마다 고칠 필요가 없다. LEAN 원본
    # (calmar 1.2 픽스처)은 lean_native 로 보존된다 — 숨기지 않고 자리만 이동.
    assert result["metrics"]["risk"]["calmar_ratio"] == result["metrics"]["shared"]["risk"]["calmar_ratio"]
    assert result["metrics"]["lean_native"]["risk"]["calmar_ratio"] == 1.2
    # 거래 통계는 곡선과 무관해 LEAN 값 그대로다.
    assert result["metrics"]["trading"]["profit_factor"] == 2.3
