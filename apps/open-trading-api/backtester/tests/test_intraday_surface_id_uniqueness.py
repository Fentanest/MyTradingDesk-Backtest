from collections import Counter
import json
from pathlib import Path

from kis_mcp_strategy_presets_support import list_strategy_runtime_presets


REPO_ROOT = Path(__file__).resolve().parents[4]
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def test_dynamic_runtime_catalog_ids_are_unique() -> None:
    # S5 removed the static execute selector; both UI consumers now share this
    # backend catalog, so uniqueness belongs at its source.
    ids = [str(item["id"]) for item in list_strategy_runtime_presets()]
    counts = Counter(ids)
    duplicates = sorted(template_id for template_id, count in counts.items() if count > 1)

    assert ids
    assert not duplicates, f"duplicate runtime catalog ids: {duplicates}"


def test_experimental_validation_case_ids_are_unique_per_surface() -> None:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    duplicates: list[str] = []
    for section in ("backtest_smoke_cases", "watchbot_invariant_cases"):
        ids = [str(case["strategy_id"]) for case in matrix.get(section, [])]
        counts = Counter(ids)
        duplicates.extend(
            f"{section}:{template_id}"
            for template_id, count in counts.items()
            if count > 1
        )

    assert not duplicates, f"duplicate validation surface ids: {sorted(duplicates)}"
