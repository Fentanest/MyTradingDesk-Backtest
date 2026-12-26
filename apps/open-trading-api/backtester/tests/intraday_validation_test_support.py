from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import sys
from typing import Any

import yaml


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
INTRADAY_MATRIX_PATH = BACKTESTER_ROOT / "validation" / "intraday_preset_matrix.json"
# The 2026-06-05 validation matrix is historical evidence for the large
# intraday research pack.  Since 359ae806 that pack intentionally lives in
# templates_experimental and is not part of the default runtime catalog.
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"

# These expectations are intentionally fixed test data.  Do not derive them
# from the template under test: doing so would make metadata drift self-fulfilling.
EXPECTED_WATCH_BOT_METADATA_BY_STRATEGY: dict[str, dict[str, Any]] = {
    "bb_volume_breakout_3m": {
        "signal_timeframe": "3m",
        "time_window": {
            "allow_entry_after_hhmm": "09:06",
            "allow_entry_before_hhmm": "14:30",
            "force_exit_at_hhmm": "15:12",
            "allow_overnight": False,
        },
    },
    "macd_bull_divergence_3m": {
        "signal_timeframe": "3m",
        "time_window": {
            "allow_entry_after_hhmm": "09:12",
            "allow_entry_before_hhmm": "14:10",
            "force_exit_at_hhmm": "15:12",
            "allow_overnight": False,
        },
    },
    "ma20_stoch_pullback_15m": {
        "signal_timeframe": "15m",
        "time_window": {
            "allow_entry_after_hhmm": "09:30",
            "allow_entry_before_hhmm": "14:45",
            "force_exit_at_hhmm": "15:10",
            "allow_overnight": False,
        },
    },
    "opening_range_reclaim_3m": {
        "signal_timeframe": "3m",
        "time_window": {
            "allow_entry_after_hhmm": "09:15",
            "allow_entry_before_hhmm": "14:30",
            "force_exit_at_hhmm": "15:12",
            "allow_overnight": False,
        },
    },
    "orb_supercycle_trail_15m": {
        "signal_timeframe": "15m",
        "time_window": {
            "allow_entry_after_hhmm": "09:15",
            "allow_entry_before_hhmm": "14:15",
            "force_exit_at_hhmm": "15:10",
            "allow_overnight": False,
        },
    },
    "rsi_ema_pullback_3m": {
        "signal_timeframe": "3m",
        "time_window": {
            "allow_entry_after_hhmm": "09:06",
            "allow_entry_before_hhmm": "14:30",
            "force_exit_at_hhmm": "15:12",
            "allow_overnight": False,
        },
    },
    "vwap_compression_breakout_15m": {
        "signal_timeframe": "15m",
        "time_window": {
            "allow_entry_after_hhmm": "10:00",
            "allow_entry_before_hhmm": "14:30",
            "force_exit_at_hhmm": "15:10",
            "allow_overnight": False,
        },
    },
}


def load_intraday_validation_matrix() -> dict[str, Any]:
    return json.loads(INTRADAY_MATRIX_PATH.read_text(encoding="utf-8"))


def iter_intraday_validation_cases() -> list[dict[str, Any]]:
    matrix = load_intraday_validation_matrix()
    return [
        *matrix.get("backtest_smoke_cases", []),
        *matrix.get("watchbot_invariant_cases", []),
    ]


def intraday_matrix_strategy_ids() -> set[str]:
    return {case["strategy_id"] for case in iter_intraday_validation_cases()}


def template_path_for_strategy(strategy_id: str) -> Path:
    return TEMPLATES_DIR / f"{strategy_id}.kis.yaml"


def load_intraday_template_doc(strategy_id: str) -> dict[str, Any]:
    path = template_path_for_strategy(strategy_id)
    return yaml.safe_load(path.read_text(encoding="utf-8")) or {}


def assert_intraday_watch_bot_metadata(strategy_id: str) -> None:
    expected = EXPECTED_WATCH_BOT_METADATA_BY_STRATEGY[strategy_id]
    doc = load_intraday_template_doc(strategy_id)
    watch_bot = doc.get("watch_bot")

    assert isinstance(watch_bot, dict), f"watch_bot metadata missing: {strategy_id}"
    assert watch_bot.get("signal_timeframe") == expected["signal_timeframe"], (
        f"watch_bot.signal_timeframe drifted: {strategy_id}"
    )
    assert watch_bot.get("time_window") == expected["time_window"], (
        f"watch_bot.time_window drifted: {strategy_id}"
    )


def validate_intraday_template(strategy_id: str) -> list[str]:
    # Imported lazily: the WTS checkout has no kis_backtest package and does not call this.
    from kis_backtest.file.loader import StrategyFileLoader

    return StrategyFileLoader.validate(template_path_for_strategy(strategy_id))


def load_validation_module(
    path: Path | str, name: str | None = None, *, register: bool = True
) -> Any:
    """Load a validation runner/manifest module directly from its file path."""
    source = Path(path).resolve()
    module_name = name or source.stem
    spec = importlib.util.spec_from_file_location(module_name, source)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    if register:
        sys.modules[module_name] = module
    spec.loader.exec_module(module)
    return module


def strategy_indicator_ids(doc: dict[str, Any]) -> set[str]:
    strategy = doc.get("strategy") or {}
    indicators = strategy.get("indicators") or []
    out: set[str] = set()
    for item in indicators:
        if isinstance(item, dict):
            indicator_id = item.get("id")
            if indicator_id:
                out.add(str(indicator_id))
    return out


def enabled_risk_rules(doc: dict[str, Any]) -> list[str]:
    risk = doc.get("risk") or {}
    enabled: list[str] = []
    for name, block in risk.items():
        if isinstance(block, dict) and block.get("enabled"):
            enabled.append(name)
    return enabled
