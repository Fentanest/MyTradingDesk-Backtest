"""BT #103: 템플릿 이중 사본 정합·레거시 수리·리포트 통화 표기 회귀."""

from __future__ import annotations

import time
from pathlib import Path

import pandas as pd
import pytest
from kis_backtest.file.templates import TEMPLATES_DIR, get_template_path, list_templates
from kis_backtest.lean.data_converter import DataConverter
from kis_backtest.lean.result_formatter import ResultFormatter
from kis_mcp.report_html import render_backtest_report

CANONICAL = Path(__file__).resolve().parents[1] / "templates"


def test_template_copies_are_byte_identical():
    canon = {p.name: p.read_bytes() for p in CANONICAL.glob("*.kis.yaml")}
    pkg = {p.name: p.read_bytes() for p in TEMPLATES_DIR.glob("*.kis.yaml")}
    assert canon.keys() == pkg.keys()
    assert canon == pkg


def test_list_templates_sorted_and_path_guard():
    names = list_templates()
    assert names == sorted(names)
    for bad in ("../x", "a/b", "a\\b", ".."):
        with pytest.raises(ValueError):
            get_template_path(bad)
    assert get_template_path(names[0]).exists()


def test_order_fee_extracted_and_utc_timestamp():
    fee = ResultFormatter._extract_order_fee({"orderFee": {"value": {"amount": 12.5}}})
    assert fee == 12.5
    assert ResultFormatter._extract_order_fee({}) == 0.0
    trades = ResultFormatter._convert_trades(
        {"orders": [{"status": 3, "symbol": {"value": "a"}, "quantity": 1, "price": 2,
                     "orderFee": {"value": {"amount": 3}}}]}
    )
    assert trades[0]["commission"] == 3.0


def test_legacy_position_sizer_is_removed_and_real_atr_volatility_sizing_is_declared():
    """BT #81 R3: 가짜 켈리 상수의 미사용 레거시 모듈을 지우고, 실제 `atr_risk`·`volatility_target` 이 대신한다."""
    import importlib

    import kis_backtest
    import yaml
    from kis_backtest.file import normalization as normalization
    from kis_backtest.file.schema import KisStrategyFile
    from lean_backend.strategy_support import validate_lean_document

    with pytest.raises(ModuleNotFoundError):
        importlib.import_module("kis_backtest.strategies.risk.position_sizer")
    assert not hasattr(kis_backtest, "PositionSizer") and not hasattr(kis_backtest, "SizingMethod")

    entry = {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}
    document = {
        "version": "1.2", "metadata": {"name": "atr"},
        "strategy": {"id": "atr", "entry": entry, "exit": entry,
                     "position_sizing": {"basis": "atr_risk", "value": 1, "atr_period": 14, "atr_multiplier": 2}},
        "risk": {"volatility_target": {"enabled": True, "target_annual_pct": 15, "lookback_bars": 20, "max_scale": 1}},
    }
    normalization.normalize_document(document)
    KisStrategyFile.model_validate(document)  # 스키마는 실제 ATR·변동성 사이징을 받아들인다.
    with pytest.raises(ValueError, match="LEAN_PORTFOLIO_RISK_UNSUPPORTED"):
        validate_lean_document(yaml.safe_dump(document))  # LEAN 은 같은 판단을 보장하지 못해 명시 거절한다.


def _payload(**extra):
    return {"initial_capital": 1000, "final_capital": 1100, "net_profit": 100,
            "trades": [{"price": 150, "profit": 10, "symbol": "X"}], "metrics": {}, **extra}


def test_report_currency_us_uses_dollar():
    html = render_backtest_report("t", _payload(market="us"))
    assert "$" in html and "₩" not in html
    assert "$" in render_backtest_report("t", _payload(assumptions={"currency": "USD"}))


def test_report_currency_kr_uses_won():
    html = render_backtest_report("t", _payload(market="kr"))
    assert "₩" in html and "$1,000" not in html


def test_us_export_keeps_four_decimals(tmp_path):
    df = pd.DataFrame({"date": pd.to_datetime(["2024-01-02"]), "open": [123.4567],
                       "high": [123.4567], "low": [123.4567], "close": [123.4567], "volume": [10]})
    path = DataConverter.export({"AAPL": df}, str(tmp_path), "us")["AAPL"]
    assert "123.4567" in path.read_text()


def test_equity_curve_dates_are_utc(monkeypatch):
    ts = 1704153600  # 2024-01-02 00:00:00 UTC
    res = {"charts": {"Strategy Equity": {"series": {"Equity": {"values": [[ts, 1, 1, 1, 1]]}}}}}
    try:
        monkeypatch.setenv("TZ", "Pacific/Kiritimati")
        time.tzset()
        assert ResultFormatter._convert_equity_curve(res, 1)["dates"] == ["2024-01-02"]
    finally:
        monkeypatch.undo()
        time.tzset()


def test_usd_keeps_cents():
    assert "$150.25" in render_backtest_report("t", _payload(market="us", initial_capital=150.25))
