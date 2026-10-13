from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_daily_curve_test_support import perform_daily_backtest_result


@pytest.mark.asyncio
async def test_service_perform_backtest_daily_returns_symbol_and_equity_curves(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    result = await perform_daily_backtest_result(monkeypatch, tmp_path)

    assert result["symbol_curves"]["005930"]["2024-05-01"] == 100_000_000
    assert result["symbol_curves"]["005930"]["2024-05-03"] == round(100_000_000 * (104 / 101), 4)
    assert "2024-05-03" in result["equity_curve"]
