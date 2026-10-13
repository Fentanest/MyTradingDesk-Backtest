from __future__ import annotations

from pathlib import Path

import yaml

from kis_mcp_strategy_presets_support import list_strategy_runtime_presets


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
OPEN_TRADING_API_ROOT = BACKTESTER_ROOT.parent
TEMPLATES_DIR = BACKTESTER_ROOT / "templates"
STRATEGY_EXECUTOR_PATH = (
    OPEN_TRADING_API_ROOT
    / "strategy_builder"
    / "frontend"
    / "src"
    / "hooks"
    / "useStrategyExecutor.ts"
)


def _intraday_template_ids() -> list[str]:
    ids: list[str] = []
    for path in sorted(TEMPLATES_DIR.glob("*.kis.yaml")):
        doc = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        strategy = doc.get("strategy") or {}
        if strategy.get("category") == "intraday":
            ids.append(str(strategy.get("id") or path.stem.replace(".kis", "")))
    return ids


def test_all_intraday_templates_are_exposed_in_executor_and_catalog() -> None:
    intraday_ids = _intraday_template_ids()
    assert intraday_ids, "expected at least one intraday preset template"

    runtime_ids = {str(item["id"]) for item in list_strategy_runtime_presets()}
    executor_text = STRATEGY_EXECUTOR_PATH.read_text(encoding="utf-8")

    # S5 removed the static StrategySelector/card inventories. The executor
    # consumes the backend catalog, so prove preset IDs at that boundary
    # rather than duplicating them as frontend string literals.
    missing_runtime = sorted(set(intraday_ids) - runtime_ids)

    assert not missing_runtime, f"intraday presets missing from runtime catalog: {missing_runtime}"
    assert "listStrategies()" in executor_text
    assert "listStrategyTemplates()" in executor_text
