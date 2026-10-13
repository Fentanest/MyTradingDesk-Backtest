from __future__ import annotations

import importlib.util
from pathlib import Path

from intraday_validation_test_support import (
    enabled_risk_rules,
    load_intraday_template_doc,
    load_intraday_validation_matrix,
    strategy_indicator_ids,
)


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
MANIFEST_SCRIPT = BACKTESTER_ROOT / "validation" / "build_intraday_execution_manifest.py"


def _load_build_manifest():
    spec = importlib.util.spec_from_file_location("intraday_execution_manifest", MANIFEST_SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.build_manifest


def test_intraday_execution_manifest_materializes_matrix_cases() -> None:
    matrix = load_intraday_validation_matrix()
    manifest = _load_build_manifest()(matrix, TEMPLATES_DIR)

    assert len(manifest["backtest_smoke_runs"]) == len(matrix.get("backtest_smoke_cases", []))
    assert len(manifest["watchbot_invariant_runs"]) == len(matrix.get("watchbot_invariant_cases", []))


def test_watchbot_time_window_cases_keep_executable_metadata_or_dsl_guard() -> None:
    matrix = load_intraday_validation_matrix()

    for case in [
        *matrix.get("backtest_smoke_cases", []),
        *matrix.get("watchbot_invariant_cases", []),
    ]:
        strategy_id = case["strategy_id"]
        doc = load_intraday_template_doc(strategy_id)
        watch_bot = doc.get("watch_bot") or {}
        time_window = watch_bot.get("time_window") or {}

        if not time_window:
            continue
        indicators = strategy_indicator_ids(doc)
        if "time_window_guard" in indicators:
            continue
        # The current watch-bot enforces these fields outside the strategy DSL.
        # Older baseline presets legitimately carry scheduler metadata without
        # duplicating a time_window_guard indicator in the strategy graph.
        assert time_window.get("allow_entry_after_hhmm")
        assert time_window.get("allow_entry_before_hhmm")
        assert "allow_overnight" in time_window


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
