from __future__ import annotations

from typing import Any


def build_order_result(*orders: Any) -> dict[str, list[Any]]:
    return {"orders": list(orders)}
