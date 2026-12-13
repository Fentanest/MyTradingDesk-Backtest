from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_intraday_backtest_support import build_intraday_backtest_service
from lean_service_intraday_completion_support import patch_intraday_backtest_success
from lean_service_intraday_request_support import build_intraday_yaml_request


@pytest.mark.asyncio
async def test_service_perform_backtest_intraday_returns_summary_payload(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_intraday_backtest_service(tmp_path)
    request = build_intraday_yaml_request()
    patch_intraday_backtest_success(service, monkeypatch)

    result = await service._perform_backtest("job-intraday", request)

    assert result["interval"] == "5m"
    assert result["benchmark_curve"] is None
    # 분봉에는 비교 지수가 없다: 알파·베타 등은 0.0 으로 꾸미지 않고 null, 사유를 경고로 남긴다.
    assert result["metrics"]["greeks"] == {"alpha": None, "beta": None}
    assert result["metrics"]["benchmark"] == {"information_ratio": None, "tracking_error": None, "treynor_ratio": None}
    assert "분봉 벤치마크 없음: 분봉 지수 데이터가 없어 알파·베타 및 비교 곡선을 산출하지 않습니다." in result["data_warnings"]
    assert result["trades_count"] == 2
