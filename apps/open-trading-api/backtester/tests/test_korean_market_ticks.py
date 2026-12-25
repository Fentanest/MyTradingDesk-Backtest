"""PY-003: KRX tick helpers share the canonical codegen tick table."""

from __future__ import annotations

import pytest
from kis_backtest.codegen.krx_ticks import krx_tick_size
from kis_backtest.utils.korean_market import get_tick_size, round_to_tick

_TICK_DATE = "2023-01-25"
_BAND_CASES = (
    (1_000, 1),
    (3_000, 5),
    (10_000, 10),
    (30_000, 50),
    (120_000, 100),
    (250_000, 500),
    (600_000, 1_000),
)
_BOUNDARIES = (
    (0, 1),
    (1_999, 1),
    (2_000, 5),
    (4_999, 5),
    (5_000, 10),
    (19_999, 10),
    (20_000, 50),
    (49_999, 50),
    (50_000, 100),
    (199_999, 100),
    (200_000, 500),
    (499_999, 500),
    (500_000, 1_000),
    (1_816_000, 1_000),
)


@pytest.mark.parametrize("market", ("KOSPI", "KOSDAQ"))
@pytest.mark.parametrize(("price", "expected"), _BAND_CASES)
def test_get_tick_size_matches_canonical_table(
    market: str, price: float, expected: int
) -> None:
    assert krx_tick_size(price, _TICK_DATE, market, "STOCK") == expected
    assert get_tick_size(price) == expected


@pytest.mark.parametrize("market", ("KOSPI", "KOSDAQ"))
@pytest.mark.parametrize(("price", "expected"), _BOUNDARIES)
def test_get_tick_size_matches_band_boundaries(
    market: str, price: float, expected: int
) -> None:
    assert krx_tick_size(price, _TICK_DATE, market, "STOCK") == expected
    assert get_tick_size(price) == expected


@pytest.mark.parametrize("market", ("KOSPI", "KOSDAQ"))
@pytest.mark.parametrize(("price", "_expected"), _BAND_CASES)
def test_round_to_tick_uses_canonical_tick(
    market: str, price: float, _expected: int
) -> None:
    tick = krx_tick_size(price, _TICK_DATE, market, "STOCK")
    probe = price + tick * 0.6
    assert round_to_tick(probe, "up") == price + tick
    assert round_to_tick(probe, "down") == price
    assert round_to_tick(probe, "nearest") == price + tick
