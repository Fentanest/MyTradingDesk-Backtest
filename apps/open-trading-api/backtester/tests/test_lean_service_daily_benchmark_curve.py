from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_daily_curve_test_support import perform_daily_backtest_result


@pytest.mark.asyncio
async def test_service_perform_backtest_daily_returns_benchmark_curve(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    result = await perform_daily_backtest_result(monkeypatch, tmp_path)

    assert result["benchmark_curve"] is not None
