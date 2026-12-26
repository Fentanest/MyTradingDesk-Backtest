from __future__ import annotations

from pathlib import Path

from intraday_validation_test_support import (
    enabled_risk_rules,
    load_intraday_template_doc,
    load_intraday_validation_matrix,
    load_validation_module,
)

BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
MANIFEST_SCRIPT = BACKTESTER_ROOT / "validation" / "build_intraday_execution_manifest.py"


def _load_manifest_module():
    return load_validation_module(MANIFEST_SCRIPT, "intraday_execution_manifest")


def _load_build_manifest():
    return _load_manifest_module().build_manifest


def test_intraday_execution_manifest_preserves_risk_and_time_metadata() -> None:
    matrix = load_intraday_validation_matrix()
    manifest = _load_build_manifest()(matrix, TEMPLATES_DIR)

    for case in manifest["backtest_smoke_runs"]:
        doc = load_intraday_template_doc(case["strategy_id"])
        assert case["enabled_risk_rules"] == enabled_risk_rules(doc)
        assert case["watch_bot"]["signal_timeframe"] == case["signal_timeframe"]
        assert "execution_costs" in case["watch_bot"]
        assert case["backtest_costs"]["commission_rate"] == case["execution_costs_pct"]["commission_rate_pct"] / 100.0
        assert case["backtest_costs"]["tax_rate"] == case["execution_costs_pct"]["tax_rate_pct"] / 100.0
        assert case["backtest_costs"]["slippage"] == case["execution_costs_pct"]["slippage_rate_pct"] / 100.0

    for case in manifest["watchbot_invariant_runs"]:
        assert case["symbols"]


def test_backtest_costs_from_pct_does_not_zero_fill_missing_keys() -> None:
    mod = _load_manifest_module()
    assert mod.backtest_costs_from_pct({}) == {}
    assert mod.backtest_costs_from_pct({"commission_rate_pct": 0.015}) == {
        "commission_rate": 0.015 / 100.0,
    }


def test_build_manifest_propagates_broker_to_backtest_costs() -> None:
    matrix = load_intraday_validation_matrix()
    manifest = _load_build_manifest()(matrix, TEMPLATES_DIR, broker="kiwoom")

    for section in ("backtest_smoke_runs", "watchbot_invariant_runs"):
        assert manifest[section]
        for case in manifest[section]:
            assert case["backtest_costs"]["broker"] == "kiwoom"
