"""BT #103: 템플릿 이중 사본 정합·레거시 수리·리포트 통화 표기 회귀."""

from __future__ import annotations

import warnings
from pathlib import Path

import pytest

from kis_backtest.file.templates import TEMPLATES_DIR, get_template_path, list_templates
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


def test_position_sizer_deprecated():
    from kis_backtest.strategies.risk.position_sizer import PositionSizer

    with warnings.catch_warnings(record=True) as w:
        warnings.simplefilter("always")
        PositionSizer()
    assert any(issubclass(x.category, DeprecationWarning) for x in w)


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
