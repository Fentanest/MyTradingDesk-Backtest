"""상류 b4e6249 중 현행 백테스터 구조에 이식한 보안 계약."""

from __future__ import annotations

import re

import pytest
from pydantic import ValidationError

from kis_backtest.core.schema import IndicatorSchema
from kis_backtest.file.schema import StrategyConfig
from kis_backtest.lean.project_manager import LeanProjectManager


def test_generated_run_id_is_single_safe_path_component() -> None:
    run_id = LeanProjectManager.generate_run_id("bt_custom")
    assert re.fullmatch(r"bt_custom_\d{14}_[0-9a-f]{12}", run_id)
    LeanProjectManager._validate_run_id(run_id)


@pytest.mark.parametrize("run_id", ["../escape", "a/b", r"a\b", "C:escape", ".", "line\nbreak"])
def test_project_manager_rejects_path_like_run_ids(tmp_path, run_id: str) -> None:
    LeanProjectManager.set_workspace(str(tmp_path))
    with pytest.raises(ValueError, match="Invalid run ID"):
        LeanProjectManager._project_path(run_id, create_root=True)


def test_project_manager_rejects_duplicate_project(tmp_path) -> None:
    LeanProjectManager.set_workspace(str(tmp_path))
    kwargs = dict(
        run_id="bt_safe",
        symbols=["005930"],
        start_date="2026-01-02",
        end_date="2026-01-31",
        initial_capital=1_000_000,
    )
    LeanProjectManager.create_project(**kwargs)
    with pytest.raises(FileExistsError):
        LeanProjectManager.create_project(**kwargs)


def test_strategy_id_rejects_source_and_path_injection() -> None:
    with pytest.raises(ValidationError, match="strategy.id"):
        StrategyConfig(id="bad/../../id")


def test_indicator_alias_rejects_generated_source_boundary() -> None:
    with pytest.raises(ValidationError, match="code-generation characters"):
        IndicatorSchema(id="sma", alias="safe']; injected = 1 #")
