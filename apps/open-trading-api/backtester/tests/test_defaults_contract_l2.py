"""#130: 별칭·기본값 단일 정의(contracts/strategy/defaults.json)와 position_sizing·risk fail-closed."""
from __future__ import annotations

import json
from pathlib import Path

import pytest

from kis_backtest.core.schema import PositionSizingSchema, _normalize_stop_loss_basis
from kis_backtest.file import normalization as n
from kis_backtest.file.schema import KisStrategyFile

DEFAULTS = json.loads(
    (Path(__file__).resolve().parents[4] / "contracts" / "strategy" / "defaults.json").read_text("utf-8")
)

ENTRY = {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}


def doc(sizing=None, risk=None, graph=None) -> dict:
    strategy = {"id": "t", "entry": ENTRY}
    if sizing is not None:
        strategy["position_sizing"] = sizing
    if graph is not None:
        strategy["graph"] = graph
    out = {"version": "1.2", "metadata": {"name": "t"}, "strategy": strategy}
    if risk is not None:
        out["risk"] = risk
    return out


def graph(rule: str | None, data: dict | None = None, outgoing: bool = True) -> dict:
    node_data = {**({"rule": rule} if rule else {}), **(data or {})}
    edge = {"source": "r", "target": "s"} if outgoing else {"source": "s", "target": "r"}
    return {
        "nodes": [
            {"id": "r", "kind": "risk", "data": node_data},
            {"id": "s", "kind": "action", "data": {"action": "sell"}},
        ],
        "edges": [edge],
    }


def test_python_constants_match_defaults_contract() -> None:
    assert n.STOP_LOSS_BASIS_DEFAULT == DEFAULTS["stop_loss_basis_default"]
    assert n.STOP_LOSS_BASIS_ALIASES == DEFAULTS["stop_loss_basis_aliases"]
    assert n.POSITION_SIZING_ALIASES == DEFAULTS["position_sizing_aliases"]
    assert PositionSizingSchema.ALIASES == DEFAULTS["position_sizing_aliases"]


@pytest.mark.parametrize("sizing,code", [
    ([1], "EXECUTION_TYPE_MISMATCH: strategy.position_sizing: expected mapping"),
    ({"basis": "equity_percent", "value": 10}, "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
    ({"basis": "equity_pct", "value": 0}, "POSITION_SIZING_INVALID: strategy.position_sizing.value"),
    ({"basis": "equity_pct"}, "POSITION_SIZING_INVALID: strategy.position_sizing.value"),
    ({"value": 10}, "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
    ({}, "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
    ({"fixed_cash": -5}, "POSITION_SIZING_INVALID: strategy.position_sizing.fixed_cash"),
    ({"fixed_cash": 1000, "value": 5}, "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
])
def test_position_sizing_is_fail_closed(sizing, code) -> None:
    with pytest.raises(ValueError, match=code):
        n.normalize_document(doc(sizing=sizing))


def test_position_sizing_valid_forms_pass() -> None:
    for sizing in (None, {"basis": "capital_pct", "value": 10}, {"fixed_cash": 1000}):
        n.normalize_document(doc(sizing=sizing))


@pytest.mark.parametrize("risk,code", [
    ({"stop_loss": {"percent": 5}}, "risk.stop_loss.enabled"),
    ({"take_profit": {}}, "risk.take_profit.enabled"),
    ({"stop_loss": {"enabled": True}}, "risk.stop_loss.percent"),
    ({"trailing_stop": {"enabled": True}}, "risk.trailing_stop.percent"),
    ({"break_even": {"enabled": True, "percent": 1, "basis": "moon"}}, "risk.break_even.basis"),
])
def test_risk_blocks_are_fail_closed(risk, code) -> None:
    with pytest.raises(ValueError, match="RISK_FIELD_INVALID: " + code):
        n.normalize_document(doc(risk=risk))


def test_risk_blocks_valid_forms_pass() -> None:
    n.normalize_document(doc(risk={"stop_loss": {"enabled": True, "percent": 5, "basis": "account_pct"}}))
    n.normalize_document(doc(risk={"stop_loss": {"enabled": False}}))
    n.normalize_document(doc())


def test_stop_loss_basis_has_no_silent_fallback() -> None:
    assert _normalize_stop_loss_basis(None) == "entry_pct"
    assert _normalize_stop_loss_basis("Capital_PCT") == "equity_pct"
    for bad in ("equity_percent", "", 5):
        with pytest.raises(ValueError, match="RISK_FIELD_INVALID: risk.stop_loss.basis"):
            _normalize_stop_loss_basis(bad)


def test_position_sizing_schema_rejects_unknown_basis_and_bad_value() -> None:
    assert PositionSizingSchema(basis="capital_pct", value=10).normalized_basis == "equity_pct"
    with pytest.raises(ValueError, match="POSITION_SIZING_INVALID"):
        PositionSizingSchema(basis="moon", value=10)
    for value in (0, float("inf"), float("nan")):
        with pytest.raises(ValueError):
            PositionSizingSchema(basis="equity_pct", value=value)


@pytest.mark.parametrize("rule,data,risk", [
    ("stop_loss", {}, {}),
    ("break_even", {}, {"break_even": {"enabled": False}}),
    ("time_stop", {"max_bars": 0}, {}),
    ("time_window_guard", {}, {}),
    ("bogus", {}, {}),
    (None, {"max_bars": 3}, {}),
])
def test_graph_risk_nodes_require_their_pairing(rule, data, risk) -> None:
    with pytest.raises(ValueError, match="RISK_NODE_CONFIG_MISSING"):
        n.normalize_document(doc(risk=risk, graph=graph(rule, data)))


def test_graph_risk_nodes_paired_or_display_only_pass() -> None:
    n.normalize_document(doc(risk={"stop_loss": {"enabled": True, "percent": 5}}, graph=graph("stop_loss")))
    n.normalize_document(doc(graph=graph("time_stop", {"max_bars": 3})))
    # R3-BLOCKING-3: risk_time_stop paired via top-level risk.time_stop.max_bars / max_days
    n.normalize_document(doc(risk={"time_stop": {"enabled": True, "max_bars": 5}}, graph=graph("time_stop")))
    n.normalize_document(doc(risk={"time_stop": {"enabled": False, "max_bars": 5}}, graph=graph("time_stop")))
    n.normalize_document(doc(risk={"time_stop": {"enabled": True, "max_days": 3}}, graph=graph("time_stop")))
    n.normalize_document(doc(risk={"time_stop": {"enabled": False, "max_days": 3}}, graph=graph("time_stop")))
    n.normalize_document(doc(graph=graph("time_window_guard", {"after": "09:30"})))
    # 나가는 간선이 없는 표시용 risk 노드(risk_rules)는 짝 검증 대상이 아니다.
    n.normalize_document(doc(graph=graph("stop_loss", outgoing=False)))

    # Unpaired time_stop (no node.data.max_bars and no risk.time_stop.max_bars/max_days) still fails
    with pytest.raises(ValueError, match="RISK_NODE_CONFIG_MISSING"):
        n.normalize_document(doc(risk={"time_stop": {"enabled": True, "force_exit_at_hhmm": "1515"}}, graph=graph("time_stop")))


def test_validation_path_is_wired_into_file_schema() -> None:
    with pytest.raises(ValueError, match="POSITION_SIZING_INVALID"):
        KisStrategyFile.model_validate(doc(sizing={"basis": "moon", "value": 10}))
