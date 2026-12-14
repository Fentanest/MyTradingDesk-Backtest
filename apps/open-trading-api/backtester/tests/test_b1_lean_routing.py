"""BT #80 B1: LEAN supports candle_close fills only; other fill models are refused explicitly.

The Go gateway side of the same matrix is `TestB1FillModelRoutingMatrix`.
"""
from __future__ import annotations

import json
from pathlib import Path

import pytest
from lean_backend.service import LeanBacktestError, validate_lean_market_context
from lean_service_us_request_support import build_us_daily_request

MATRIX = json.loads((Path(__file__).parent / "fixtures" / "b1_fill_model_routing_matrix.json").read_text())["cases"]


@pytest.mark.parametrize("case", MATRIX, ids=lambda c: f"{c['fill_model']}-{c['engine'] or 'auto'}")
def test_lean_rejection_matches_the_shared_matrix(case) -> None:
    update = {} if case["fill_model"] is None else {"fill_model": case["fill_model"]}
    request = build_us_daily_request().model_copy(update=update)
    if case["lean_rejects"]:
        with pytest.raises(LeanBacktestError, match="LEAN_FILL_MODEL_UNSUPPORTED"):
            validate_lean_market_context(request)
    else:
        validate_lean_market_context(request)


def test_fill_model_survives_request_parsing() -> None:
    base = build_us_daily_request().model_dump()
    assert type(build_us_daily_request())(**{**base, "fill_model": "intraday_hl"}).fill_model == "intraday_hl"
