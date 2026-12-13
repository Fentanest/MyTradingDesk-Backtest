from __future__ import annotations

from pathlib import Path
from typing import Any

from lean_service_trades_test_support import build_service


def load_trades(tmp_path: Path, result: Any, interval: str = "5m", market: str = "krx"):
    service = build_service(tmp_path)
    return service._load_trades(result, interval=interval, market=market)
