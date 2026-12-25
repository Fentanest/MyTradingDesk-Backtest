#!/usr/bin/env python3
"""Build execution-ready intraday smoke manifests from the validation matrix.

This keeps Phase 5 validation closer to runnable operations by turning each
matrix case into a concrete manifest entry with:
- template path
- resolved indicator ids
- enabled risk rules
- watch-bot time window metadata
- operator checks

The manifest still does not execute backtests or watch-bots by itself, but it
acts as the machine-readable handoff for future smoke runners.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

import yaml

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import load_matrix

DEFAULT_MATRIX_PATH = Path(__file__).with_name("intraday_preset_matrix.json")
# This pipeline validates the archived 2026-06-05 intraday research matrix,
# not the deliberately small default runtime catalog (359ae806).
DEFAULT_TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"


def load_template_doc(templates_dir: Path, strategy_id: str) -> dict[str, Any]:
    path = templates_dir / f"{strategy_id}.kis.yaml"
    return yaml.safe_load(path.read_text(encoding="utf-8")) or {}


def indicator_ids(doc: dict[str, Any]) -> list[str]:
    strategy = doc.get("strategy") or {}
    indicators = strategy.get("indicators") or []
    out: list[str] = []
    for item in indicators:
        if isinstance(item, dict) and item.get("id"):
            out.append(str(item["id"]))
    return out


def enabled_risk_rules(doc: dict[str, Any]) -> list[str]:
    risk = doc.get("risk") or {}
    enabled: list[str] = []
    for name, block in risk.items():
        if isinstance(block, dict) and block.get("enabled"):
            enabled.append(name)
    return enabled


def execution_costs_pct(doc: dict[str, Any]) -> dict[str, float]:
    watch_bot = doc.get("watch_bot") or {}
    execution_costs = watch_bot.get("execution_costs") or {}
    out: dict[str, float] = {}
    for key in ("commission_rate_pct", "tax_rate_pct", "slippage_rate_pct"):
        value = execution_costs.get(key)
        if isinstance(value, (int, float)):
            out[key] = float(value)
    return out


def backtest_costs_from_pct(costs_pct: dict[str, float]) -> dict[str, float]:
    # 템플릿에 적힌 값만 사용자 입력으로 넘긴다. 없는 값을 0 으로 채우면
    # 비용 기본표 대신 무비용으로 계산된다.
    keys = {"commission_rate_pct": "commission_rate", "tax_rate_pct": "tax_rate", "slippage_rate_pct": "slippage"}
    return {name: float(costs_pct[key]) / 100.0 for key, name in keys.items() if key in costs_pct}


def _with_broker(costs: dict[str, Any], broker: str | None) -> dict[str, Any]:
    """수수료 기본값 축(증권사 id). 없으면 템플릿 비용·CLI 값만 보낸다."""
    return {**costs, "broker": broker} if broker else costs


def signal_timeframe(case: dict[str, Any], watch_bot: dict[str, Any]) -> str:
    """Resolve old matrix rows without copying metadata out of the template.

    Thirty historical backtest rows predate the explicit matrix field.  The
    template is the strategy contract, so its watch-bot timeframe is the only
    safe fallback; filename inference would silently bless drift.
    """
    value = case.get("signal_timeframe") or watch_bot.get("signal_timeframe")
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{case.get('strategy_id', '<unknown>')}: signal_timeframe is missing")
    return value.strip()


def build_manifest(matrix: dict[str, Any], templates_dir: Path, broker: str | None = None) -> dict[str, Any]:
    manifest: dict[str, Any] = {
        "version": matrix.get("version", "unknown"),
        "description": matrix.get("description", "").strip(),
        "backtest_smoke_runs": [],
        "watchbot_invariant_runs": [],
    }
    default_symbols = list(matrix.get("default_symbols") or [])

    def symbols_for(case: dict[str, Any]) -> list[str]:
        return list(case.get("symbols") or default_symbols)

    backtest_symbols_by_strategy = {
        case["strategy_id"]: symbols_for(case)
        for case in matrix.get("backtest_smoke_cases", [])
        if case.get("strategy_id")
    }

    for case in matrix.get("backtest_smoke_cases", []):
        strategy_id = case["strategy_id"]
        doc = load_template_doc(templates_dir, strategy_id)
        watch_bot = doc.get("watch_bot") or {}
        timeframe = signal_timeframe(case, watch_bot)
        costs_pct = execution_costs_pct(doc)
        manifest["backtest_smoke_runs"].append(
            {
                "strategy_id": strategy_id,
                "signal_timeframe": timeframe,
                "symbols": symbols_for(case),
                "template_path": str((templates_dir / f"{strategy_id}.kis.yaml").resolve()),
                "indicator_ids": indicator_ids(doc),
                "enabled_risk_rules": enabled_risk_rules(doc),
                "execution_costs_pct": costs_pct,
                "backtest_costs": _with_broker(backtest_costs_from_pct(costs_pct), broker),
                "watch_bot": {
                    "signal_timeframe": watch_bot.get("signal_timeframe"),
                    "time_window": watch_bot.get("time_window") or {},
                    "execution_costs": costs_pct,
                    "note": watch_bot.get("note") or "",
                },
                "checks": case.get("checks", []),
            }
        )

    for case in matrix.get("watchbot_invariant_cases", []):
        strategy_id = case["strategy_id"]
        doc = load_template_doc(templates_dir, strategy_id)
        watch_bot = doc.get("watch_bot") or {}
        timeframe = signal_timeframe(case, watch_bot)
        costs_pct = execution_costs_pct(doc)
        manifest["watchbot_invariant_runs"].append(
            {
                "strategy_id": strategy_id,
                "signal_timeframe": timeframe,
                "symbols": list(
                    case.get("symbols")
                    or backtest_symbols_by_strategy.get(strategy_id)
                    or default_symbols
                ),
                "template_path": str((templates_dir / f"{strategy_id}.kis.yaml").resolve()),
                "indicator_ids": indicator_ids(doc),
                "enabled_risk_rules": enabled_risk_rules(doc),
                "execution_costs_pct": costs_pct,
                "backtest_costs": _with_broker(backtest_costs_from_pct(costs_pct), broker),
                "watch_bot": {
                    "signal_timeframe": watch_bot.get("signal_timeframe"),
                    "time_window": watch_bot.get("time_window") or {},
                    "execution_costs": costs_pct,
                    "note": watch_bot.get("note") or "",
                },
                "checks": case.get("checks", []),
            }
        )

    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description="Build intraday smoke execution manifest")
    parser.add_argument("--matrix", default=str(DEFAULT_MATRIX_PATH), help="Path to the intraday preset matrix JSON")
    parser.add_argument("--templates", default=str(DEFAULT_TEMPLATES_DIR), help="Path to the preset templates directory")
    parser.add_argument("--output", default="-", help="Output path for the generated manifest JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    parser.add_argument("--broker", default=None, help="Broker id for commission defaults (kiwoom/toss/ls/kis_bankis/kis_branch)")
    args = parser.parse_args()

    matrix = load_matrix(Path(args.matrix))
    manifest = build_manifest(matrix, Path(args.templates), broker=args.broker)
    payload = json.dumps(manifest, ensure_ascii=False, indent=2 if args.pretty else None)

    if args.output == "-":
        print(payload)
    else:
        Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
