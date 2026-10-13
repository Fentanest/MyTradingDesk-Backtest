from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "index_intraday_validation_baselines.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_baselines_index", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_build_index_tracks_latest_baseline(tmp_path: Path) -> None:
    module = _load_module()

    _write_json(
        tmp_path / "20260605T010000Z.json",
        {
            "baseline_name": "20260605T010000Z",
            "promoted_at": "2026-06-05T01:10:00Z",
            "overall_status": "passed",
            "strategy_ids": ["opening_range_breakout_15m"],
        },
    )
    _write_json(
        tmp_path / "20260605T020000Z.json",
        {
            "baseline_name": "20260605T020000Z",
            "promoted_at": "2026-06-05T02:10:00Z",
            "overall_status": "passed",
            "strategy_ids": ["orb_supercycle_trail_15m"],
        },
    )

    index = module.build_index(tmp_path)

    assert index["total_baselines"] == 2
    assert index["status_counts"] == {"passed": 2}
    assert index["latest_baseline"]["baseline_name"] == "20260605T020000Z"
    assert index["latest_baseline"]["strategy_ids"] == ["orb_supercycle_trail_15m"]
