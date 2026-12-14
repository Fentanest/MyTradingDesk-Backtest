"""BT #81 R3: LEAN 은 공유 현금 원장이 필요한 포트폴리오 위험 규칙을 LEAN_PORTFOLIO_RISK_UNSUPPORTED 로 거절한다.

Go 게이트웨이 쪽(자동 Rust 라우팅)은 같은 고정자료를 읽는 `TestPortfolioRiskRoutingMatrix` 이다.
"""
from __future__ import annotations

import json
from pathlib import Path

import pytest
import yaml
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_backend.strategy_support import validate_lean_document
from lean_service_us_request_support import build_us_daily_request

CASES = json.loads((Path(__file__).parent / "fixtures" / "portfolio_risk_routing_matrix.json").read_text())["cases"]


def _document(case: dict) -> str:
    strategy = {"id": "t", "entry": {"logic": "AND", "conditions": [{"indicator": "close", "operator": "greater_than", "value": 1}]}}
    if "position_sizing" in case:
        strategy["position_sizing"] = case["position_sizing"]
    document = {"version": "1.2", "metadata": {"name": "t"}, "strategy": strategy}
    if "risk" in case:
        document["risk"] = case["risk"]
    return yaml.safe_dump(document)


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["name"])
def test_lean_refuses_exactly_the_portfolio_risk_cases_with_the_canonical_code(case) -> None:
    request = build_us_daily_request()
    if case["portfolio_allocation"]:
        request = request.model_copy(update={"portfolio_allocation": case["portfolio_allocation"]})
    try:
        validate_lean_document(_document(case))
        validate_lean_market_context(request)
    except (ValueError, LeanBacktestError) as exc:
        assert case["lean_rejects"], f"unexpected refusal: {exc}"
        assert str(exc).startswith("LEAN_PORTFOLIO_RISK_UNSUPPORTED"), str(exc)
        assert "LEAN_PROTECT_LEDGER_UNSUPPORTED" not in str(exc)
    else:
        assert not case["lean_rejects"]


def test_equal_rebalance_keeps_its_own_refusal_code() -> None:
    request = build_us_daily_request().model_copy(update={"portfolio_allocation": "equal_rebalance"})
    with pytest.raises(LeanBacktestError, match="LEAN_MARKET_CONTEXT_UNSUPPORTED"):
        validate_lean_market_context(request)
