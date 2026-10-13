from __future__ import annotations

import json
from pathlib import Path


BACKTESTER_DIR = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_DIR / "templates_experimental"
MATRIX_PATH = BACKTESTER_DIR / "validation" / "intraday_preset_matrix.json"


def _strategy_id_from_template(path: Path) -> str:
    suffix = ".kis.yaml"
    assert path.name.endswith(suffix)
    return path.name[: -len(suffix)]


def _intraday_template_ids() -> set[str]:
    strategy_ids: set[str] = set()
    for path in TEMPLATES_DIR.glob("*.kis.yaml"):
        strategy_id = _strategy_id_from_template(path)
        if strategy_id.endswith("_3m") or strategy_id.endswith("_15m"):
            strategy_ids.add(strategy_id)
    return strategy_ids


def _matrix_strategy_ids(section: str) -> set[str]:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    return {case["strategy_id"] for case in matrix[section]}


def test_all_intraday_templates_are_covered_by_backtest_smoke_matrix() -> None:
    missing = sorted(
        _intraday_template_ids() - _matrix_strategy_ids("backtest_smoke_cases")
    )
    assert not missing, f"Missing backtest_smoke_cases coverage for: {missing}"


def test_all_intraday_templates_are_covered_by_watchbot_invariant_matrix() -> None:
    missing = sorted(
        _intraday_template_ids() - _matrix_strategy_ids("watchbot_invariant_cases")
    )
    assert not missing, f"Missing watchbot_invariant_cases coverage for: {missing}"
