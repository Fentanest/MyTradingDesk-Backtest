from __future__ import annotations

from kis_mcp_report_test_support import get_completed_report_response


def test_get_report_json_returns_risk_and_trading_metrics(monkeypatch, tmp_path) -> None:
    response = get_completed_report_response(monkeypatch, tmp_path)

    assert response["success"] is True
    assert response["data"]["sharpe_ratio"] == 1.2
    assert response["data"]["sortino_ratio"] == 1.7
    assert response["data"]["total_trades"] == 8
    assert response["data"]["win_rate"] == 62.5
