from strategy_schema_alias_test_support import validate_strategy_with_indicator_aliases


def test_strategy_config_normalizes_indicator_aliases_before_validation():
    strategy = validate_strategy_with_indicator_aliases()

    assert strategy.indicators[0].id == "maximum"
    assert strategy.indicators[0].alias == "maximum_1"
    assert strategy.indicators[1].id == "minimum"
    assert strategy.indicators[1].alias == "minimum_1"
