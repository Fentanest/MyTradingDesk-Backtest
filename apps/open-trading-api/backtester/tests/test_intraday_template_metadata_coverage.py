from __future__ import annotations

from pathlib import Path

import yaml


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"


def _intraday_template_docs():
    docs = []
    for path in sorted(TEMPLATES_DIR.glob("*.kis.yaml")):
        doc = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        strategy = doc.get("strategy") or {}
        if strategy.get("category") == "intraday":
            docs.append((path, doc))
    return docs


def test_intraday_templates_all_have_watchbot_metadata() -> None:
    intraday_docs = _intraday_template_docs()
    assert intraday_docs

    for path, doc in intraday_docs:
        watch_bot = doc.get("watch_bot") or {}
        assert watch_bot, f"{path.name}: watch_bot metadata is required"
        assert watch_bot.get("signal_timeframe"), f"{path.name}: watch_bot.signal_timeframe is required"
        assert str(watch_bot.get("note") or "").strip(), f"{path.name}: watch_bot.note is required"

        time_window = watch_bot.get("time_window") or {}
        assert time_window, f"{path.name}: watch_bot.time_window is required"
        assert time_window.get("allow_entry_after_hhmm"), f"{path.name}: allow_entry_after_hhmm is required"
        assert time_window.get("allow_entry_before_hhmm"), f"{path.name}: allow_entry_before_hhmm is required"
        assert "allow_overnight" in time_window, f"{path.name}: allow_overnight is required"
        if time_window.get("allow_overnight") is False:
            assert time_window.get("force_exit_at_hhmm"), f"{path.name}: force_exit_at_hhmm is required when allow_overnight=false"

        execution_costs = watch_bot.get("execution_costs") or {}
        assert execution_costs, f"{path.name}: watch_bot.execution_costs is required"
        assert "commission_rate_pct" in execution_costs, f"{path.name}: commission_rate_pct is required"
        assert "tax_rate_pct" in execution_costs, f"{path.name}: tax_rate_pct is required"
        assert "slippage_rate_pct" in execution_costs, f"{path.name}: slippage_rate_pct is required"


def test_intraday_template_signal_timeframe_matches_filename_suffix() -> None:
    for path, doc in _intraday_template_docs():
        timeframe = str(((doc.get("watch_bot") or {}).get("signal_timeframe")) or "")
        if "_3m" in path.stem:
            assert timeframe == "3m", f"{path.name}: expected 3m signal_timeframe"
        if "_15m" in path.stem:
            assert timeframe == "15m", f"{path.name}: expected 15m signal_timeframe"
