from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_intraday_curve_test_support import perform_intraday_backtest_result


@pytest.mark.asyncio
async def test_service_perform_backtest_intraday_returns_symbol_curve(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    result = await perform_intraday_backtest_result(monkeypatch, tmp_path)

    assert "005930" in result["symbol_curves"]
    assert result["symbol_curves"]["005930"]["2024-05-01 10:00"] == 100_000_000
    assert result["symbol_curves"]["005930"]["2024-05-01 10:05"] == round(100_000_000 * (106 / 100), 4)
