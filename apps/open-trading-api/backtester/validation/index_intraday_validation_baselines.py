#!/usr/bin/env python3
"""Index committed intraday validation baseline snapshots."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any

_VALIDATION_DIR = Path(__file__).resolve().parent
if str(_VALIDATION_DIR) not in sys.path:
    sys.path.insert(0, str(_VALIDATION_DIR))

from _common import count_statuses, load_json, write_json_cli


def summarize_baseline(path: Path) -> dict[str, Any] | None:
    if path.suffix.lower() != ".json":
        return None
    payload = load_json(path)
    summary = payload.get("summary") if isinstance(payload.get("summary"), dict) else {}
    return {
        "baseline_name": str(payload.get("baseline_name") or path.stem),
        "baseline_path": str(path.resolve()),
        "promoted_at": str(payload.get("promoted_at") or ""),
        "overall_status": str(payload.get("overall_status") or summary.get("overall_status") or "missing"),
        "strategy_ids": list(payload.get("strategy_ids") or []),
        "report_dir": str(payload.get("report_dir") or ""),
    }


def build_index(baselines_dir: Path) -> dict[str, Any]:
    entries = [
        entry
        for path in sorted(baselines_dir.glob("*.json"))
        if (entry := summarize_baseline(path)) is not None
    ] if baselines_dir.exists() else []

    entries.sort(key=lambda entry: (entry["promoted_at"], entry["baseline_name"]))

    status_counts = count_statuses(entries)

    latest_baseline = entries[-1] if entries else None
    return {
        "baselines_dir": str(baselines_dir.resolve()),
        "total_baselines": len(entries),
        "status_counts": status_counts,
        "latest_baseline": latest_baseline,
        "baselines": entries,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Index committed intraday validation baselines")
    parser.add_argument("--baselines-dir", required=True, help="Directory containing baseline snapshot JSON files")
    parser.add_argument("--output", default="-", help="Output path for index JSON, or '-' for stdout")
    parser.add_argument("--pretty", action="store_true", help="Pretty-print JSON output")
    args = parser.parse_args()

    write_json_cli(
        build_index(Path(args.baselines_dir)),
        output=args.output,
        pretty=args.pretty,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
