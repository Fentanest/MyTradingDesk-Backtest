from __future__ import annotations

from kis_mcp_optimize_test_support import run_optimize_with_local_parameter_grid


def test_run_optimize_reports_local_parameter_grid_combinations(monkeypatch, tmp_path) -> None:
    _, response, scheduled = run_optimize_with_local_parameter_grid(monkeypatch, tmp_path)

    assert response["success"] is True
    assert response["data"]["total_combinations"] == 4
    assert len(scheduled) == 1
