#!/usr/bin/env python3
"""Compare two intraday validation summaries and surface regressions/progress."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


STATUS_ORDER = {
    "missing": 0,
    "failed": 1,
    "planned": 2,
    "partial": 3,
    "passed": 4,
}


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def resolve_summary_path(path: Path) -> Path:
    if path.is_dir():
        return path / "summary.json"
    return path


def extract_summary(payload: dict[str, Any]) -> dict[str, Any]:
    summary = payload.get("summary")
    if isinstance(summary, dict):
        return summary
    return payload


def load_summary_payload(path: Path) -> dict[str, Any]:
    return extract_summary(load_json(resolve_summary_path(path)))


def run_key(kind: str, run: dict[str, Any]) -> str:
    strategy_id = str(run.get("strategy_id") or "")
    if kind == "watchbot":
        stock_code = str(run.get("stock_code") or run.get("signal_timeframe") or "")
        return f"{strategy_id}:{stock_code}"
    return strategy_id


def compare_runs(kind: str, baseline_runs: list[dict[str, Any]], current_runs: list[dict[str, Any]]) -> dict[str, Any]:
    baseline_map = {run_key(kind, run): run for run in baseline_runs}
    current_map = {run_key(kind, run): run for run in current_runs}

    regressions: list[dict[str, Any]] = []
    progressions: list[dict[str, Any]] = []
    added: list[dict[str, Any]] = []
    removed: list[dict[str, Any]] = []

    keys = sorted(set(baseline_map) | set(current_map))
    for key in keys:
        baseline = baseline_map.get(key)
        current = current_map.get(key)
        if baseline is None and current is not None:
            added.append({"key": key, "status": current.get("status")})
            continue
        if baseline is not None and current is None:
            removed.append({"key": key, "status": baseline.get("status")})
            continue
        assert baseline is not None and current is not None
        baseline_status = str(baseline.get("status") or "missing").strip().lower()
        current_status = str(current.get("status") or "missing").strip().lower()
        baseline_score = STATUS_ORDER.get(baseline_status, -1)
        current_score = STATUS_ORDER.get(current_status, -1)
        if current_score < baseline_score:
            regressions.append(
                {
                    "key": key,
                    "baseline_status": baseline_status,
                    "current_status": current_status,
                }
            )
        elif current_score > baseline_score:
            progressions.append(
                {
                    "key": key,
                    "baseline_status": baseline_status,
                    "current_status": current_status,
                }
            )

    return {
        "kind": kind,
        "regressions": regressions,
        "progressions": progressions,
        "added": added,
        "removed": removed,
    }


def compare_summaries(baseline: dict[str, Any], current: dict[str, Any]) -> dict[str, Any]:
    baseline_overall = str(baseline.get("overall_status") or "missing").strip().lower()
    current_overall = str(current.get("overall_status") or "missing").strip().lower()
    overall_regressed = STATUS_ORDER.get(current_overall, -1) < STATUS_ORDER.get(baseline_overall, -1)

    backtest = compare_runs(
        "backtest",
        list((baseline.get("backtest") or {}).get("runs") or []),
        list((current.get("backtest") or {}).get("runs") or []),
    )
    watchbot = compare_runs(
        "watchbot",
        list((baseline.get("watchbot") or {}).get("runs") or []),
        list((current.get("watchbot") or {}).get("runs") or []),
    )

    regressions = []
    if overall_regressed:
        regressions.append(
            {
                "kind": "overall",
                "baseline_status": baseline_overall,
                "current_status": current_overall,
            }
        )
    regressions.extend({"kind": "backtest", **item} for item in backtest["regressions"])
    regressions.extend({"kind": "watchbot", **item} for item in watchbot["regressions"])

    return {
        "baseline_overall_status": baseline_overall,
        "current_overall_status": current_overall,
        "overall_regressed": overall_regressed,
        "backtest": backtest,
        "watchbot": watchbot,
        "regressions": regressions,
        "has_regressions": len(regressions) > 0,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare two intraday validation suite summaries")
    parser.add_argument("--baseline", required=True, help="Baseline summary.json or report directory")
    parser.add_argument("--current", required=True, help="Current summary.json or report directory")
    parser.add_argument("--output", default="-", help="Output path for comparison JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    payload = json.dumps(
        compare_summaries(
            load_summary_payload(Path(args.baseline)),
            load_summary_payload(Path(args.current)),
        ),
        ensure_ascii=False,
        indent=2 if args.pretty else None,
    )
    if args.output == "-":
        print(payload)
    else:
        Path(args.output).write_text(payload + ("\n" if not payload.endswith("\n") else ""), encoding="utf-8")

    result = json.loads(payload)
    return 1 if result["has_regressions"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
