from __future__ import annotations

from kis_mcp_report_test_support import get_completed_report_response


def test_get_report_json_returns_summary_fields(monkeypatch, tmp_path) -> None:
    response = get_completed_report_response(monkeypatch, tmp_path)

    assert response["success"] is True
    assert response["data"]["strategy_name"] == "sma_crossover"
    assert response["data"]["period"] == "2024-01-01 ~ 2024-12-31"
    assert response["data"]["net_profit"] == 1_200_000
