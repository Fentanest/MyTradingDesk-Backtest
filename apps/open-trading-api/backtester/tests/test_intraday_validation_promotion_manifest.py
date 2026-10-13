from __future__ import annotations

import importlib.util
import json
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "build_intraday_validation_promotion_manifest.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_promotion_manifest", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_json(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def test_manifest_uses_latest_committed_baseline_when_explicit_baseline_is_missing(tmp_path: Path) -> None:
    module = _load_module()

    report_dir = tmp_path / "reports" / "20260605T050000Z"
    baselines_dir = tmp_path / "baselines"
    comparisons_dir = tmp_path / "comparisons"
    report_dir.mkdir(parents=True)
    _write_json(report_dir / "summary.json", {"overall_status": "passed"})
    _write_json(report_dir / "manifest.json", {"backtest_smoke_runs": [], "watchbot_invariant_runs": []})
    _write_json(
        baselines_dir / "20260605T040000Z.json",
        {
            "baseline_name": "20260605T040000Z",
            "overall_status": "passed",
            "summary": {"overall_status": "passed"},
        },
    )

    payload = module.build_promotion_manifest(
        report_dir=report_dir,
        baselines_dir=baselines_dir,
        comparisons_dir=comparisons_dir,
        baseline=None,
    )

    assert payload["report_name"] == "20260605T050000Z"
    assert payload["summary_exists"] is True
    assert payload["manifest_exists"] is True
    assert payload["comparison_baseline_path"] == str((baselines_dir / "20260605T040000Z.json").resolve())
    assert payload["planned_comparison_path"] == str(
        (comparisons_dir / "20260605T050000Z__vs__20260605T040000Z.json").resolve()
    )
    compare_command = payload["commands"]["compare_against_baseline"]
    assert "--baseline" in compare_command
    assert str(baselines_dir / "20260605T040000Z.json") in compare_command
    assert "--baselines-dir" not in compare_command
    assert any(item["id"] == "compare-against-baseline" and item["required"] for item in payload["checklist"])


def test_manifest_prefers_explicit_baseline_for_compare_command(tmp_path: Path) -> None:
    module = _load_module()

    report_dir = tmp_path / "reports" / "20260605T060000Z"
    baselines_dir = tmp_path / "baselines"
    comparisons_dir = tmp_path / "comparisons"
    explicit_baseline = baselines_dir / "manual-baseline.json"
    report_dir.mkdir(parents=True)
    _write_json(report_dir / "summary.json", {"overall_status": "passed"})
    _write_json(report_dir / "manifest.json", {"backtest_smoke_runs": [], "watchbot_invariant_runs": []})
    _write_json(explicit_baseline, {"baseline_name": "manual-baseline", "summary": {"overall_status": "passed"}})

    payload = module.build_promotion_manifest(
        report_dir=report_dir,
        baselines_dir=baselines_dir,
        comparisons_dir=comparisons_dir,
        baseline=explicit_baseline,
    )

    assert payload["comparison_baseline_path"] == str(explicit_baseline.resolve())
    assert "--baseline" in payload["commands"]["compare_against_baseline"]
    assert str(explicit_baseline) in payload["commands"]["compare_against_baseline"]
