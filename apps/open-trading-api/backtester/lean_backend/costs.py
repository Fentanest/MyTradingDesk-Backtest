"""백테스트 거래 비용 기본표 해석(국장). Rust `backtester/costs.rs` 와 같은 규칙.

정본은 같은 폴더의 `backtest_cost_defaults.json` 하나다(Rust 는 컴파일 시 포함).
- 수수료: 사용자 입력(0 포함)이 있으면 그 값, 없으면 선택한 증권사의 공식 기본 요율
  (시장·거래소·상품별). 증권사도 입력도 없으면 거부 — 모든 증권사에 공통인 수수료는 없다.
- 매도세: 사용자 입력이 있으면 그 값, 없으면 체결일 기간표(증권거래세+농어촌특별세).
  백테스트 구간을 표가 덮지 못하면 거부.
- 슬리피지: 입력할 때만(생략 = 0).
표를 읽지 못하거나 값을 정할 수 없으면 0 으로 계산하지 않고 실행을 거부한다.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass
from pathlib import Path
from typing import Any

COST_TABLE_PATH = Path(__file__).with_name("backtest_cost_defaults.json")
OPEN_END = "9999-12-31"


class CostResolutionError(ValueError):
    """비용 기본값을 정할 수 없다 — 실행 거부 사유."""


@dataclass(frozen=True)
class ResolvedCosts:
    broker: str | None
    commission_input: float | None
    commission_rates: dict[str, float]
    slippage: float
    # 사용자가 입력한 매도세(없으면 None). 적용값은 sell_tax_schedule.
    tax_rate_input: float | None
    # 종목별 체결일 기간표: [{"from","to","securities_tax","rural_tax"}] (구간과 겹치는 것만)
    sell_tax_schedule: dict[str, list[dict[str, Any]]]
    fee_schedule: str

    def sell_taxes(self, symbol: str, trading_date: str) -> tuple[float, float]:
        """이 종목·체결일의 (증권거래세, 농특세). Rust `ResolvedCosts::sell_taxes` 와 같다."""
        for row in self.sell_tax_schedule[symbol]:
            if (row["from"] or "0000-01-01") <= trading_date <= (row["to"] or OPEN_END):
                return row["securities_tax"], row["rural_tax"]
        raise CostResolutionError(f"COST_HISTORY_UNAVAILABLE: {symbol} {trading_date}")


def _check_periods(rows: list[dict[str, Any]], key: str) -> None:
    rows = sorted(rows, key=lambda r: r["from"])
    for prev, cur in zip(rows, rows[1:]):
        if prev["to"] is None or _next_day(prev["to"]) != cur["from"]:
            raise CostResolutionError(f"COST_TABLE_INVALID: {key} 기간이 이어지지 않음 {prev['to']}→{cur['from']}")


def _next_day(day: str) -> str:
    from datetime import date, timedelta

    return (date.fromisoformat(day) + timedelta(days=1)).isoformat()


def load_cost_table(path: Path = COST_TABLE_PATH) -> dict[str, Any]:
    try:
        table = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise CostResolutionError(f"COST_TABLE_UNAVAILABLE: {exc}") from exc
    if not isinstance(table, dict) or table.get("schema_version") != 2:
        raise CostResolutionError("COST_TABLE_UNAVAILABLE: schema_version")
    groups: dict[tuple[str, str], list[dict[str, Any]]] = {}
    for row in table.get("kr_sell_tax", []):
        groups.setdefault((row["board"], row["product"]), []).append(row)
    for (board, product), rows in groups.items():
        _check_periods(rows, f"kr_sell_tax {board}/{product}")
    return table


def _explicit_rate(name: str, value: float | None) -> float | None:
    if value is None:
        return None
    if not math.isfinite(value) or value < 0 or value >= 1:
        raise CostResolutionError(f"COST_INPUT_INVALID: {name}={value} (0 이상 1 미만 소수)")
    return float(value)


def _broker(table: dict[str, Any], broker: str | None) -> dict[str, Any] | None:
    if broker is None or not broker.strip():
        return None
    row = next((b for b in table.get("brokers", []) if b.get("id") == broker.strip()), None)
    if row is None:
        raise CostResolutionError(f"COST_INPUT_INVALID: broker={broker}")
    return row


def _covering(rows: list[dict[str, Any]], start: str, end: str) -> list[dict[str, Any]] | None:
    """[start, end] 를 빈틈없이 덮는 행들(겹치는 것만). 못 덮으면 None."""
    rows = sorted(rows, key=lambda r: r["from"])
    hit = [r for r in rows if r["from"] <= end and (r["to"] or OPEN_END) >= start]
    if not hit or hit[0]["from"] > start or (hit[-1]["to"] or OPEN_END) < end:
        return None
    return hit


def resolve_kr_costs(
    table: dict[str, Any],
    *,
    broker: str | None,
    venue: str,
    instruments: dict[str, dict[str, str]],
    symbols: list[str],
    start_date: str,
    end_date: str,
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
) -> ResolvedCosts:
    commission_input = _explicit_rate("commission_rate", commission_rate)
    tax_input = _explicit_rate("tax_rate", tax_rate)
    slippage_value = _explicit_rate("slippage", slippage) or 0.0
    venue = (venue or "krx").strip().lower() or "krx"
    broker_row = _broker(table, broker)

    used_table = False
    commission_rates: dict[str, float] = {}
    sell_tax_schedule: dict[str, list[dict[str, Any]]] = {}
    for symbol in symbols:
        meta = instruments.get(symbol) or {}
        board, product = meta.get("market", ""), meta.get("product", "")
        if commission_input is not None:
            commission_rates[symbol] = commission_input
        else:
            if broker_row is None:
                raise CostResolutionError(
                    "COST_DEFAULT_UNAVAILABLE: commission — 증권사를 고르거나 수수료를 입력하세요"
                )
            axis = "kr_etf_etn" if product in ("ETF", "ETN") else "kr_stock"
            rate = (broker_row.get(axis) or {}).get(venue)
            if rate is None:
                raise CostResolutionError(
                    f"COST_DEFAULT_UNAVAILABLE: commission {broker_row['id']} {axis}/{venue} — 수수료를 입력하세요"
                )
            commission_rates[symbol] = float(rate)
            used_table = True
        if tax_input is not None:
            sell_tax_schedule[symbol] = [
                {"from": None, "to": None, "securities_tax": tax_input, "rural_tax": 0.0}
            ]
            continue
        rows = [
            r
            for r in table.get("kr_sell_tax", [])
            if r["product"] == product and r["board"] in ("*", board)
        ]
        hit = _covering(rows, start_date, end_date)
        if hit is None:
            raise CostResolutionError(
                f"COST_HISTORY_UNAVAILABLE: sell tax {symbol} {board}/{product} {start_date}~{end_date} — "
                "근거 있는 세율 기간 밖입니다. 거래세를 입력하거나 기간을 줄이세요"
            )
        sell_tax_schedule[symbol] = [
            {
                "from": r["from"],
                "to": r["to"],
                "securities_tax": float(r["securities_tax"]),
                "rural_tax": float(r["rural_tax"]),
            }
            for r in hit
        ]
        used_table = True

    return ResolvedCosts(
        broker=broker_row["id"] if broker_row else None,
        commission_input=commission_input,
        commission_rates=commission_rates,
        slippage=slippage_value,
        tax_rate_input=tax_input,
        sell_tax_schedule=sell_tax_schedule,
        fee_schedule=f"official_basic_{table['as_of']}" if used_table else "user_explicit_rates",
    )
