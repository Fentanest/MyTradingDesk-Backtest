"""Execution inputs and shared price/ledger rules emitted into standalone LEAN.

USD rules mirror Rust backtester/portfolio.rs; KRW retains historical KRX ticks.
"""
import inspect
import math

from .krx_ticks import krx_tick_size

PROFILES = {
    "krx": {"currency": "KRW", "scale": 1, "price_rule": "tick", "minimum_price": 1},
    "us": {"currency": "USD", "scale": 10000, "price_rule": "proportional", "minimum_price": 0.0001},
}


def execution_fill_price(price, slip, is_buy, trading_date, market, product, profile):
    if price <= 0:
        return price
    if profile["price_rule"] == "tick":
        tick = krx_tick_size(price, trading_date, market, product)
        raw = price * slip
        return (math.ceil((price + raw) / tick) * tick if is_buy
                else max(math.floor((price - raw) / tick) * tick, tick))
    target = price * (1 + max(slip, 0)) if is_buy else max(price * (1 - max(slip, 0)), profile["minimum_price"])
    # Rust rounds the per-share fill before multiplying by quantity.
    scale = profile["scale"]
    return max(1, math.floor(target * scale + 0.5)) / scale


FILL_SOURCE = inspect.getsource(execution_fill_price)
