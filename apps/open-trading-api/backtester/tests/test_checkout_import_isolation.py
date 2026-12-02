"""검사 대상 체크아웃의 backtester 패키지가 import 되는지 확인한다."""

from __future__ import annotations

from pathlib import Path

import kis_backtest
import lean_backend

BACKTESTER_DIR = Path(__file__).resolve().parents[1]


def test_backtester_packages_come_from_this_checkout() -> None:
    for module in (kis_backtest, lean_backend):
        path = Path(module.__file__).resolve()
        assert path.is_relative_to(BACKTESTER_DIR), f"{module.__name__} imported from {path}"
