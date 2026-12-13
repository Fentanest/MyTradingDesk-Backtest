from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_intraday_curve_test_support import perform_intraday_backtest_result


@pytest.mark.asyncio
async def test_service_perform_backtest_intraday_returns_equity_curve(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    result = await perform_intraday_backtest_result(monkeypatch, tmp_path)

    assert "2024-05-01T09:00:00+09:00" in result["equity_curve"]
    assert "2024-05-01T09:10:00+09:00" in result["equity_curve"]
