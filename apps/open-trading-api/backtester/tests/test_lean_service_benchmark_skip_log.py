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

    import json

    import lean_service_backtest_daily_run_patch_support as output_support
    original = output_support.write_fake_algorithm_result
    def write_result_with_forming_notice(output_dir):
        original(output_dir)
        (output_dir / 'data_warnings.json').write_text(json.dumps(['forming 자료 없음 1회'], ensure_ascii=False))
    monkeypatch.setattr(output_support, 'write_fake_algorithm_result', write_result_with_forming_notice)
    result, status = await perform_benchmark_failure_backtest(service, monkeypatch)
    assert 'forming 자료 없음 1회' in result['data_warnings']

    assert status is not None
    assert any("비교 지수 데이터를 불러오지 못해 시장 대비 성과를 계산하지 않았습니다." in entry for entry in status["logs"])
