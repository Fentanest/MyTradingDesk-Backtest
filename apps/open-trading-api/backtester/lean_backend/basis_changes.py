"""BT #150: active adjusted-price basis-change warnings for LEAN backtests.

The canonical warning text and active predicate match
``core-engine-rust/src/basis_change.rs`` and
``contracts/backtest-basis-change-warning-v1.md`` byte for byte.
"""
from __future__ import annotations

import json
from contextvars import ContextVar
from pathlib import Path

current: ContextVar["BasisChangeInput | None"] = ContextVar(
    "basis_change_input", default=None
)

COMPLETE_COVERAGE = {
    "complete_ls",
    "complete_kis",
    "no_trade_proved",
    "not_expected",
    "target_removed",
}
PERIODS = {"1d": "D", "1w": "W", "1mo": "M", "1y": "Y", "d": "D", "w": "W", "m": "M", "y": "Y"}


def warning_text(item: dict) -> str:
    return (
        f"{item['symbol']} {item['period']}: 소급 변경 감지 — 옛 배율 이력 포함 가능 "
        f"(감지 {item['detected_at']}). 다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다."
    )


def _active_change(state: dict, kr: bool = True) -> dict | None:
    if not isinstance(state, dict):
        return None
    basis = state.get("basis_change")
    has_basis = (
        isinstance(basis, dict)
    ) or state.get("last_error_class") == "basis_mismatch"
    if not has_basis:
        return None
    if not bool(state.get("was_isolated")):
        return None
    if state.get("coverage_state") in COMPLETE_COVERAGE:
        return None
    if state.get("resolved_at") is not None:
        return None
    raw_market = str(state.get("market", "")).strip().lower()
    market = "us" if raw_market == "us" or (not raw_market and not kr) else "kr"
    raw_venue = str(state.get("venue", "")).strip().lower()
    venue = "us" if market == "us" else (raw_venue if raw_venue in {"nxt", "unified"} else "krx")
    raw_symbol = str(state.get("symbol", ""))
    symbol = raw_symbol.upper() if market == "us" else raw_symbol
    detected_at = ""
    if isinstance(basis, dict):
        detected_at = str(basis.get("detected_at") or "")
    if not detected_at:
        detected_at = str(state.get("last_seen_at") or state.get("first_seen_at") or "")
    return {
        "market": market,
        "venue": venue,
        "symbol": symbol,
        "period": str(state.get("timeframe", "")),
        "detected_at": detected_at,
    }


def _state_values(raw: dict, kr: bool):
    if not isinstance(raw, dict):
        return
    if kr:
        for field in ("coordinates", "basis_markers"):
            coordinates = raw.get(field)
            if isinstance(coordinates, dict):
                for value in coordinates.values():
                    yield value
    else:
        isolated = raw.get("isolated")
        if isinstance(isolated, dict):
            for value in isolated.values():
                if isinstance(value, dict):
                    yield value.get("state")
        inflight = raw.get("inflight")
        if isinstance(inflight, dict):
            yield inflight.get("state")


def load_active_changes(root: Path) -> dict[tuple[str, str, str, str], dict]:
    found: dict[tuple[str, str, str, str], dict] = {}
    files = (
        ("_update.json", True),
        ("_us_update.json", False),
        ("_us_period_update.json", False),
    )
    for name, kr in files:
        try:
            raw = json.loads((root / "candle-store" / name).read_text())
        except (OSError, ValueError, TypeError):
            continue
        for state in _state_values(raw, kr):
            item = _active_change(state, kr)
            if item is None:
                continue
            if item["period"] not in {"D", "W", "M", "Y"}:
                continue
            key = (item["market"], item["venue"], item["symbol"], item["period"])
            found.setdefault(key, item)
    # BT #160: KR backfill basis holds in _progress.json use the same
    # UpdateCoordinateState/marker shape; checkpoint items keep precedence.
    try:
        progress_raw = json.loads((root / "candle-store" / "_progress.json").read_text())
    except (OSError, ValueError, TypeError):
        progress_raw = None
    markers = progress_raw.get("basis_markers") if isinstance(progress_raw, dict) else None
    if isinstance(markers, dict):
        for state in markers.values():
            item = _active_change(state, True)
            if item is None:
                continue
            if item["period"] not in {"D", "W", "M", "Y"}:
                continue
            key = (item["market"], item["venue"], item["symbol"], item["period"])
            found.setdefault(key, item)
    return found


class BasisChangeInput:
    def __init__(self, root: Path):
        self.changes = load_active_changes(Path(root))
        self.warned: dict[tuple[str, str, str, str], str] = {}

    def observe(self, market: str, symbol: str, timeframe: str) -> None:
        market_key = "us" if str(market).strip().lower() == "us" else "kr"
        raw_venue = str(market).strip().lower()
        venue = "us" if market_key == "us" else (raw_venue if raw_venue in {"nxt", "unified"} else "krx")
        period = PERIODS.get(str(timeframe).strip().lower(), str(timeframe).strip().upper())
        raw_symbol = str(symbol).strip()
        symbol_key = raw_symbol.upper() if market_key == "us" else raw_symbol
        key = (market_key, venue, symbol_key, period)
        item = self.changes.get(key)
        if item is not None and key not in self.warned:
            self.warned[key] = warning_text(item)

    def warnings(self) -> list[str]:
        return [self.warned[key] for key in sorted(self.warned)]
