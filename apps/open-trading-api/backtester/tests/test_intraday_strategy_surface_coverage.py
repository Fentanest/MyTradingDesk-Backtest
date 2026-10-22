from __future__ import annotations

from pathlib import Path

import yaml

from kis_mcp_strategy_presets_support import list_strategy_runtime_presets


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
OPEN_TRADING_API_ROOT = BACKTESTER_ROOT.parent
TEMPLATES_DIR = BACKTESTER_ROOT / "templates"


def _intraday_template_ids() -> list[str]:
    ids: list[str] = []
    for path in sorted(TEMPLATES_DIR.glob("*.kis.yaml")):
        doc = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        strategy = doc.get("strategy") or {}
        if strategy.get("category") == "intraday":
            ids.append(str(strategy.get("id") or path.stem.replace(".kis", "")))
    return ids


def test_all_intraday_templates_are_exposed_in_catalog() -> None:
    intraday_ids = _intraday_template_ids()
    assert intraday_ids, "expected at least one intraday preset template"

    runtime_ids = {str(item["id"]) for item in list_strategy_runtime_presets()}

    # S5 removed the static StrategySelector/card inventories; preset IDs are
    # proven at the backend catalog boundary.
    missing_runtime = sorted(set(intraday_ids) - runtime_ids)

    assert not missing_runtime, f"intraday presets missing from runtime catalog: {missing_runtime}"
