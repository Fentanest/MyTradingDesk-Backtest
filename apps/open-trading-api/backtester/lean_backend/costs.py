"""백테스트 거래 비용 기본표 해석. Rust `backtester/costs.rs` 와 같은 규칙.

정본은 같은 폴더의 `backtest_cost_defaults.json` 하나다(Rust 는 컴파일 시 포함).
사용자가 입력한 값이 있으면 그 값을, 없으면 표의 공식 기본 요율을 쓴다.
표를 읽지 못하거나 표에 없는 조합이면 0 으로 계산하지 않고 실행을 거부한다.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass
from pathlib import Path
from typing import Any

COST_TABLE_PATH = Path(__file__).with_name("backtest_cost_defaults.json")


class CostResolutionError(ValueError):
    """비용 기본값을 정할 수 없다 — 실행 거부 사유."""


@dataclass(frozen=True)
class ResolvedCosts:
    commission_rate: float
    slippage: float
    # 사용자가 입력한 매도세(없으면 None). 적용값은 sell_tax_rates.
    tax_rate_input: float | None
    sell_tax_rates: dict[str, float]
    fee_schedule: str


def load_cost_table(path: Path = COST_TABLE_PATH) -> dict[str, Any]:
    try:
        table = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise CostResolutionError(f"COST_TABLE_UNAVAILABLE: {exc}") from exc
    if not isinstance(table, dict) or table.get("schema_version") != 1:
        raise CostResolutionError("COST_TABLE_UNAVAILABLE: schema_version")
    return table


def _explicit_rate(name: str, value: float | None) -> float | None:
    if value is None:
        return None
    if not math.isfinite(value) or value < 0 or value >= 1:
        raise CostResolutionError(f"COST_INPUT_INVALID: {name}={value} (0 이상 1 미만 소수)")
    return float(value)


def resolve_kr_costs(
    table: dict[str, Any],
    *,
    venue: str,
    instruments: dict[str, dict[str, str]],
    symbols: list[str],
    commission_rate: float | None,
    tax_rate: float | None,
    slippage: float | None,
) -> ResolvedCosts:
    """국장 비용. 매도세는 종목의 시장·상품별(ETF·ETN 면제)."""
    commission_input = _explicit_rate("commission_rate", commission_rate)
    tax_input = _explicit_rate("tax_rate", tax_rate)
    slippage_value = _explicit_rate("slippage", slippage) or 0.0
    venue = (venue or "krx").strip().lower()

    used_table = False
    if commission_input is None:
        row = next(
            (r for r in table.get("commission", []) if r.get("market") == "kr" and r.get("venue") == venue),
            None,
        )
        if row is None:
            raise CostResolutionError(
                f"COST_DEFAULT_UNAVAILABLE: commission kr/{venue} — 수수료를 직접 입력하세요"
            )
        commission = float(row["rate"])
        used_table = True
    else:
        commission = commission_input

    sell_tax_rates: dict[str, float] = {}
    for symbol in symbols:
        if tax_input is not None:
            sell_tax_rates[symbol] = tax_input
            continue
        meta = instruments.get(symbol) or {}
        board, product = meta.get("market", ""), meta.get("product", "")
        row = next(
            (
                r
                for r in table.get("kr_sell_tax", [])
                if r.get("product") == product and r.get("board") in ("*", board)
            ),
            None,
        )
        if row is None:
            raise CostResolutionError(
                f"COST_DEFAULT_UNAVAILABLE: sell tax {symbol} {board}/{product} — 거래세를 직접 입력하세요"
            )
        sell_tax_rates[symbol] = float(row["rate"])
        used_table = True

    return ResolvedCosts(
        commission_rate=commission,
        slippage=slippage_value,
        tax_rate_input=tax_input,
        sell_tax_rates=sell_tax_rates,
        fee_schedule=f"official_basic_{table['as_of']}" if used_table else "user_explicit_rates",
    )
