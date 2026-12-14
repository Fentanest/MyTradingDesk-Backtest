"""BT #80 B1: LEAN supports candle_close fills only; other fill models are refused explicitly.

The Go gateway side of the same matrix is `TestB1FillModelRoutingMatrix`.
"""
from __future__ import annotations

import json
from pathlib import Path

import pytest
import yaml
from lean_backend.strategy_support import collect_lean_unsupported_strategy_features, validate_lean_document
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_us_request_support import build_us_daily_request

MATRIX = json.loads((Path(__file__).parent / "fixtures" / "b1_fill_model_routing_matrix.json").read_text())["cases"]


@pytest.mark.parametrize("case", [c for c in MATRIX if not c.get("risk") and not c.get("order")], ids=lambda c: f"{c['fill_model']}-{c['engine'] or 'auto'}")
def test_lean_rejection_matches_the_shared_matrix(case) -> None:
    update = {} if case["fill_model"] is None else {"fill_model": case["fill_model"]}
    request = build_us_daily_request().model_copy(update=update)
    if case["lean_rejects"]:
        with pytest.raises(LeanBacktestError, match="LEAN_FILL_MODEL_UNSUPPORTED"):
            validate_lean_market_context(request)
    else:
        validate_lean_market_context(request)


def _document(risk: dict) -> str:
    return yaml.safe_dump({
        "version": "1.2", "metadata": {"name": "t"},
        "strategy": {"id": "t", "entry": {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}},
        "risk": risk,
    })


@pytest.mark.parametrize("case", [c for c in MATRIX if c.get("risk")], ids=lambda c: f"{c['name']}-{c['fill_model']}-{c['engine'] or 'auto'}")
def test_s1_s2_risk_rules_and_fill_model_agree_with_go(case) -> None:
    """LEAN refuses the document or the fill model exactly when the matrix says so."""
    request = build_us_daily_request().model_copy(update={"fill_model": case["fill_model"]})
    refused = False
    try:
        validate_lean_document(_document(case["risk"]))
        validate_lean_market_context(request)
    except (ValueError, LeanBacktestError) as exc:
        refused = True
        text = str(exc)
        assert ("LEAN_PROTECT_LEDGER_UNSUPPORTED" in text) == case["risk_rejects"], text
        if not case["risk_rejects"]:
            assert "LEAN_FILL_MODEL_UNSUPPORTED" in text, text
    assert refused == case["lean_rejects"]


def test_fill_model_survives_request_parsing() -> None:
    base = build_us_daily_request().model_dump()
    assert type(build_us_daily_request())(**{**base, "fill_model": "intraday_hl"}).fill_model == "intraday_hl"


@pytest.mark.parametrize("case", [c for c in MATRIX if c.get("order")], ids=lambda c: f"{c['name']}-{c['engine'] or 'auto'}")
def test_o1_strategy_order_lean_refusal_agrees_with_go(case) -> None:
    """BT #80 O1: LEAN lists LEAN_ORDER_TYPE_UNSUPPORTED exactly for limit/stop, like the Go routing matrix."""
    document = yaml.safe_dump({
        "version": "1.2", "metadata": {"name": "t"},
        "strategy": {"id": "t", "order": case["order"],
                     "entry": {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}},
    })
    validate_lean_document(document)  # a valid order is never a document error
    reasons = collect_lean_unsupported_strategy_features(document)
    assert (reasons == ["LEAN_ORDER_TYPE_UNSUPPORTED: strategy.order.type"]) == case["order_rejects"], reasons
    assert bool(reasons) == case["lean_rejects"]
