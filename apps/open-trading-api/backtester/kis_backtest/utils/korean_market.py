"""한국 시장 유틸리티

한국 주식시장의 호가단위, 거래시간 등 처리.
"""

from __future__ import annotations

import math
from typing import Literal

from ..codegen.krx_ticks import krx_tick_size

_KRX_TICK_DATE = "2023-01-25"


def get_tick_size(price: float) -> int:
    """가격에 따른 호가단위 반환

    canonical 구현은 ``kis_backtest.codegen.krx_ticks.krx_tick_size``(2023-01-25
    통합 표)에 위임한다. KOSPI/KOSDAQ 이 같은 호가표를 쓴다.

    Args:
        price: 현재가

    Returns:
        호가단위 (원)

    Example:
        >>> get_tick_size(50000)
        100
        >>> get_tick_size(1500)
        1
    """
    return krx_tick_size(price, _KRX_TICK_DATE, "KOSPI", "STOCK")


def round_to_tick(
    price: float,
    direction: Literal["up", "down", "nearest"] = "nearest"
) -> int:
    """가격을 호가단위로 반올림
    
    Args:
        price: 원래 가격
        direction: 반올림 방향
            - "up": 올림
            - "down": 내림
            - "nearest": 반올림
    
    Returns:
        호가단위로 조정된 가격
    
    Example:
        >>> round_to_tick(50123, "nearest")
        50100
        >>> round_to_tick(50123, "up")
        50200
    """
    tick = get_tick_size(price)
    
    if direction == "up":
        return int(math.ceil(price / tick) * tick)
    elif direction == "down":
        return int(math.floor(price / tick) * tick)
    else:
        return int(round(price / tick) * tick)
