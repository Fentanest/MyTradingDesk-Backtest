from __future__ import annotations

from pathlib import Path

import pytest

from lean_service_benchmark_completion_support import perform_benchmark_failure_backtest
from lean_service_benchmark_service_support import build_benchmark_failure_service


@pytest.mark.asyncio
async def test_service_perform_backtest_records_benchmark_skip_log(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    service = build_benchmark_failure_service(tmp_path)

    _, status = await perform_benchmark_failure_backtest(service, monkeypatch)

    assert status is not None
    assert any("benchmark skipped:" in entry for entry in status["logs"])
