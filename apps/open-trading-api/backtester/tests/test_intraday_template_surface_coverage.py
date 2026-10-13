from pathlib import Path
import json

from kis_mcp_strategy_presets_support import list_strategy_runtime_presets


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[4]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates"
EXPERIMENTAL_TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
STRATEGY_EXECUTOR_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "strategy_builder"
    / "frontend"
    / "src"
    / "hooks"
    / "useStrategyExecutor.ts"
)
VALIDATION_MATRIX_PATH = BACKTESTER_ROOT / "validation" / "intraday_preset_matrix.json"


def _intraday_template_ids() -> list[str]:
    return sorted(
        path.name.removesuffix(".kis.yaml")
        for path in TEMPLATES_DIR.glob("*.kis.yaml")
        if path.name.endswith(("_3m.kis.yaml", "_15m.kis.yaml"))
    )


def test_intraday_templates_are_wired_to_execute_and_catalog() -> None:
    executor_text = STRATEGY_EXECUTOR_PATH.read_text(encoding="utf-8")
    runtime_ids = {str(item["id"]) for item in list_strategy_runtime_presets()}

    # The executor consumes the backend catalog rather than a static strategy
    # list. Validate that dynamic chain.
    missing = sorted(set(_intraday_template_ids()) - runtime_ids)
    assert not missing, f"runtime catalog missing default intraday templates: {missing}"
    assert "listStrategies()" in executor_text
    assert "listStrategyTemplates()" in executor_text


def test_intraday_surface_and_validation_ids_have_backing_templates() -> None:
    matrix = json.loads(VALIDATION_MATRIX_PATH.read_text(encoding="utf-8"))
    validation_ids = {
        case["strategy_id"]
        for case in [
            *matrix.get("backtest_smoke_cases", []),
            *matrix.get("watchbot_invariant_cases", []),
        ]
    }
    experimental_ids = {
        path.name.removesuffix(".kis.yaml")
        for path in EXPERIMENTAL_TEMPLATES_DIR.glob("*.kis.yaml")
    }

    # The historical validation matrix belongs to the explicitly excluded
    # research pack, not the default runtime catalog.
    missing = sorted(validation_ids - experimental_ids)
    assert not missing, f"validation matrix missing experimental templates: {missing}"
