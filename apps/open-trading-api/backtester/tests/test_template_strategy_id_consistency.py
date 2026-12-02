import re
from pathlib import Path

import pytest
import yaml


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates"
TEMPLATE_IDS = (
    "consecutive_moves",
    "false_breakout",
    "kospi_daily_breakout_15m_scale_in",
    "kospi_regime_15m_entry",
    "ma_divergence",
    "momentum",
    "short_term_reversal",
    "sma_crossover",
    "strong_close",
    "surge_breakout_breakeven_1m",
    "surge_breakout_trailing_1m",
    "trend_filter_signal",
    "volatility_breakout",
    "week52_high",
)
PARAM_REF = re.compile(r"\$(?:params\.)?([A-Za-z_][A-Za-z0-9_]*)")


def _param_refs(value: object) -> set[str]:
    if isinstance(value, str):
        match = PARAM_REF.fullmatch(value)
        return {match[1]} if match else set()
    if isinstance(value, dict):
        return set().union(*map(_param_refs, value.values()))
    if isinstance(value, list):
        return set().union(*map(_param_refs, value))
    return set()


def test_default_template_inventory() -> None:
    assert {path.name for path in TEMPLATES_DIR.glob("*.kis.yaml")} == {
        f"{template_id}.kis.yaml" for template_id in TEMPLATE_IDS
    }


@pytest.mark.parametrize("template_id", TEMPLATE_IDS)
def test_template_filename_matches_strategy_id(template_id: str) -> None:
    path = TEMPLATES_DIR / f"{template_id}.kis.yaml"
    strategy = yaml.safe_load(path.read_text(encoding="utf-8"))["strategy"]
    assert strategy["id"] == template_id


@pytest.mark.parametrize("template_id", TEMPLATE_IDS)
def test_template_uses_exactly_its_declared_params(template_id: str) -> None:
    path = TEMPLATES_DIR / f"{template_id}.kis.yaml"
    strategy = yaml.safe_load(path.read_text(encoding="utf-8"))["strategy"]
    declared = set(strategy["params"])
    referenced = _param_refs(
        [strategy.get(section) for section in ("indicators", "entry", "trading", "exit")]
    )
    assert referenced == declared, (
        f"Unused parameters: {sorted(declared - referenced)}. "
        f"Undeclared references: {sorted(referenced - declared)}."
    )
