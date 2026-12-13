"""BT #117: 전략 정본은 templates/*.kis.yaml 하나, 호환 계층은 그것을 직접 읽는다."""

from __future__ import annotations

from pathlib import Path

import pytest
from kis_backtest.core.strategy import StrategyDefinition
from kis_backtest.dsl.helpers import SMA
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.file.templates import TEMPLATES_DIR, get_template_path, list_templates
from kis_backtest.strategies import StrategyRegistry, get_all_strategies
from kis_backtest.strategies.base import BaseStrategy
from kis_backtest.strategies.generator import StrategyGenerator

BACKTESTER = Path(__file__).resolve().parents[1]
CANONICAL = BACKTESTER / "templates"
TEMPLATE_IDS = sorted(p.name.removesuffix(".kis.yaml") for p in CANONICAL.glob("*.kis.yaml"))


def _generator(strategy_id: str, **kwargs) -> StrategyGenerator:
    return StrategyGenerator(
        strategy_id=strategy_id,
        symbols=["005930"],
        start_date="2024-01-01",
        end_date="2024-12-31",
        **kwargs,
    )


def test_preset_directory_is_gone_and_templates_match():
    assert not (BACKTESTER / "kis_backtest/strategies/preset").exists()
    assert len(TEMPLATE_IDS) == 14
    assert {p.name: p.read_bytes() for p in CANONICAL.glob("*.kis.yaml")} == {
        p.name: p.read_bytes() for p in TEMPLATES_DIR.glob("*.kis.yaml")
    }
    assert list_templates() == TEMPLATE_IDS


@pytest.mark.parametrize("strategy_id", TEMPLATE_IDS)
def test_generator_schema_is_the_canonical_yaml(strategy_id):
    expected = StrategyFileLoader.load_as_schema(CANONICAL / f"{strategy_id}.kis.yaml")
    assert _generator(strategy_id).schema.model_dump() == expected.model_dump()


def test_param_override_replaces_yaml_defaults():
    default = _generator("sma_crossover").schema
    assert [i.params["period"] for i in default.indicators] == [5, 20]
    schema = _generator("sma_crossover", params={"fast_period": 10, "slow_period": 30}).schema
    assert [i.params["period"] for i in schema.indicators] == [10, 30]
    assert schema.effective_params == {"fast_period": 10, "slow_period": 30}


def test_registry_lists_all_templates_and_rejects_unknown_ids():
    listed = {item["id"]: item for item in get_all_strategies()}
    assert sorted(listed) == TEMPLATE_IDS == sorted(item["id"] for item in StrategyRegistry.list_all())
    assert set(listed["sma_crossover"]["params"]) == {"fast_period", "slow_period"}
    assert StrategyRegistry.get_metadata("sma_crossover")["name"] == "이동평균 골든/데드 크로스"
    assert all(StrategyRegistry.has_strategy(i) for i in TEMPLATE_IDS)
    assert not StrategyRegistry.has_strategy("no_such_strategy")
    assert StrategyRegistry.get_metadata("no_such_strategy") is None
    assert StrategyRegistry.get_param_definitions("no_such_strategy") == {}
    with pytest.raises(ValueError, match="^Unknown strategy: no_such_strategy$"):
        _generator("no_such_strategy")
    with pytest.raises(ValueError, match="^Unknown strategy: \\.\\./x$"):
        _generator("../x")


def test_user_registered_strategy_still_wins_and_is_listed():
    @StrategyRegistry.register("custom_test_bt117", name="커스텀", category="trend")
    class Custom(BaseStrategy):
        id = "custom_test_bt117"
        name = "커스텀"
        category = "trend"

        def indicators(self):
            return [SMA(3, alias="fast"), SMA(7, alias="slow")]

        def entry_condition(self):
            return SMA(3, alias="fast").crosses_above(SMA(7, alias="slow"))

        def exit_condition(self):
            return SMA(3, alias="fast").crosses_below(SMA(7, alias="slow"))

        def build(self):
            return StrategyDefinition(
                id=self.id, name=self.name, category=self.category, description="",
                indicators=[ind.to_dict() for ind in self.indicators()],
                entry=self.entry_condition().to_dict(), exit=self.exit_condition().to_dict(),
                risk_management=self.risk_management().to_dict(), params={},
            )

    try:
        assert StrategyRegistry.get("custom_test_bt117") is Custom
        assert StrategyRegistry.has_strategy("custom_test_bt117")
        assert len(get_all_strategies()) == len(TEMPLATE_IDS) + 1
        assert _generator("custom_test_bt117").schema.id == "custom_test_bt117"
    finally:
        StrategyRegistry._strategies.pop("custom_test_bt117", None)
        StrategyRegistry._metadata.pop("custom_test_bt117", None)
