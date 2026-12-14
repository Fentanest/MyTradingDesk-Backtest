"""BT #80 O1: strategy.order(지정가·스톱·TIF) — 검증, 정규화, LEAN 명시 거부. 생략 = market(기존 동작 그대로)."""
from __future__ import annotations

import copy

import pytest

from kis_backtest.file import normalization as n
from kis_backtest.file.schema import KisStrategyFile
from lean_backend.strategy_support import collect_lean_unsupported_strategy_features

import yaml

ENTRY = {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}


def doc(order=None) -> dict:
    strategy = {"id": "t", "entry": ENTRY}
    if order is not None:
        strategy["order"] = order
    return {"version": "1.2", "metadata": {"name": "t"}, "strategy": strategy}


def test_omitted_order_is_byte_identical_after_normalization() -> None:
    plain = doc()
    assert n.normalize_document(copy.deepcopy(plain)) == n.normalize_document(copy.deepcopy(doc(None)))
    assert "order" not in n.normalize_document(copy.deepcopy(plain))["strategy"]
    assert KisStrategyFile.model_validate(plain).strategy.order is None


def test_valid_forms_normalize_case_and_whitespace() -> None:
    out = n.normalize_document(doc({"type": " LIMIT ", "offset_pct": -0.5, "time_in_force": " day "}))
    assert out["strategy"]["order"] == {"type": "limit", "offset_pct": -0.5, "time_in_force": "DAY"}
    for order in (
        {"type": "market"},
        {"type": "limit"},
        {"type": "limit", "offset_ticks": -2.0, "time_in_force": "BAR"},
        {"type": "stop", "offset_pct": 20},
        {"type": "stop", "offset_ticks": -500},
    ):
        n.normalize_document(doc(order))
        KisStrategyFile.model_validate(doc(order))
    assert n.normalize_document(doc({"type": "limit", "offset_ticks": 2.0}))["strategy"]["order"]["offset_ticks"] == 2


@pytest.mark.parametrize("order,path", [
    ({"type": "market", "offset_pct": 1}, "strategy.order.offset_pct"),
    ({"type": "market", "time_in_force": "DAY"}, "strategy.order.time_in_force"),
    ({"offset_ticks": 1}, "strategy.order.offset_ticks"),
    ({"type": "limit", "offset_pct": 1, "offset_ticks": 1}, "strategy.order.offset_ticks"),
    ({"type": "stop"}, "strategy.order.offset_pct"),
    ({"type": "stop", "offset_pct": 0}, "strategy.order.offset_pct"),
    ({"type": "stop", "offset_ticks": 0}, "strategy.order.offset_ticks"),
    ({"type": "limit", "offset_pct": 20.5}, "strategy.order.offset_pct"),
    ({"type": "limit", "offset_pct": float("nan")}, "strategy.order.offset_pct"),
    ({"type": "limit", "offset_ticks": 501}, "strategy.order.offset_ticks"),
    ({"type": "limit", "offset_ticks": 1.5}, "strategy.order.offset_ticks"),
    ({"type": "limit", "offset_ticks": True}, "strategy.order.offset_ticks"),
    ({"type": "ioc"}, "strategy.order.type"),
    ({"type": 3}, "strategy.order.type"),
    ({"type": "limit", "time_in_force": "GTC"}, "strategy.order.time_in_force"),
])
def test_invalid_orders_name_the_field(order, path) -> None:
    with pytest.raises(ValueError, match=f"ORDER_FIELD_INVALID: {path}$"):
        n.normalize_document(doc(order))


def test_unknown_key_and_non_mapping_are_rejected() -> None:
    with pytest.raises(ValueError, match="UNKNOWN_EXECUTION_KEY: strategy.order.price"):
        n.normalize_document(doc({"type": "limit", "price": 3}))
    with pytest.raises(ValueError, match="EXECUTION_TYPE_MISMATCH: strategy.order: expected mapping"):
        n.normalize_document(doc("limit"))


def lean_reasons(order) -> list[str]:
    return collect_lean_unsupported_strategy_features(yaml.safe_dump(doc(order)))


def test_lean_refuses_limit_and_stop_but_not_market_or_omitted() -> None:
    assert lean_reasons(None) == []
    assert lean_reasons({"type": "market"}) == []
    assert lean_reasons({"type": " LIMIT "}) == ["LEAN_ORDER_TYPE_UNSUPPORTED: strategy.order.type"]
    assert lean_reasons({"type": "stop", "offset_pct": 1}) == ["LEAN_ORDER_TYPE_UNSUPPORTED: strategy.order.type"]
