from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "run_intraday_validation_pipeline.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_pipeline", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_pipeline_passes_without_enforced_baseline_when_assertion_passes(tmp_path: Path) -> None:
    module = _load_module()

    suite_calls: list[dict] = []
    publish_calls: list[dict] = []
    report_dir = tmp_path / "reports" / "run-1"
    report_dir.mkdir(parents=True)
    (report_dir / "summary.json").write_text('{"overall_status":"passed"}\n', encoding="utf-8")
    (report_dir / "manifest.json").write_text('{"backtest_smoke_runs":[],"watchbot_invariant_runs":[]}\n', encoding="utf-8")

    def fake_run_suite(**kwargs):
        suite_calls.append(kwargs)
        return {
            "report_dir": str(report_dir.resolve()),
            "summary": {
                "overall_status": "passed",
                "backtest": {"overall_status": "passed", "total": 2},
            },
        }

    def fake_publish_artifacts(**kwargs):
        publish_calls.append(kwargs)
        return {
            "report_name": "run-1",
            "comparison": {"passed": False, "has_regressions": True},
        }

    original_suite = module.suite_runner.run_suite
    original_publish = module.publish_runner.publish_artifacts
    module.suite_runner.run_suite = fake_run_suite
    module.publish_runner.publish_artifacts = fake_publish_artifacts
    try:
        result = module.run_pipeline(
            matrix_path=tmp_path / "matrix.json",
            templates_dir=tmp_path / "templates",
            reports_dir=tmp_path / "reports",
            report_name="run-1",
            base_url="http://127.0.0.1:2997",
            mode="prod",
            start_date="2024-05-01",
            end_date="2024-05-03",
            initial_capital=100_000_000,
            commission_rate=0.00015,
            tax_rate=0.002,
            slippage=0.001,
            timeout_seconds=30.0,
            poll_interval_seconds=2.0,
            execute=False,
            strategy_ids=None,
            allow_partial=False,
            allow_planned=False,
            require_backtest=True,
            baselines_dir=tmp_path / "baselines",
            comparisons_dir=tmp_path / "comparisons",
            baseline=None,
            promote_baseline=False,
            enforce_baseline=False,
        )
    finally:
        module.suite_runner.run_suite = original_suite
        module.publish_runner.publish_artifacts = original_publish

    assert suite_calls
    assert publish_calls
    assert result["assertion"]["passed"] is True
    assert result["passed"] is True
    assert Path(result["assertion_path"]).exists()
    assert Path(result["publish_path"]).exists()
    assert Path(result["promotion_manifest_path"]).exists()
    assert Path(result["pipeline_path"]).exists()
    assert Path(result["report_index_path"]).exists()
    assert Path(result["reports_root_index_path"]).exists()
    assert Path(result["markdown_report_path"]).exists()
    assert Path(result["reports_root_markdown_path"]).exists()
    assert Path(result["baselines_dashboard_path"]).exists()
    assert Path(result["comparisons_dashboard_path"]).exists()
    assert Path(result["validation_overview_path"]).exists()


def test_pipeline_fails_when_assertion_fails(tmp_path: Path) -> None:
    module = _load_module()
    report_dir = tmp_path / "reports" / "run-2"
    report_dir.mkdir(parents=True)
    (report_dir / "summary.json").write_text('{"overall_status":"planned"}\n', encoding="utf-8")
    (report_dir / "manifest.json").write_text('{"backtest_smoke_runs":[],"watchbot_invariant_runs":[]}\n', encoding="utf-8")

    def fake_run_suite(**kwargs):
        return {
            "report_dir": str(report_dir.resolve()),
            "summary": {
                "overall_status": "planned",
                "backtest": {"overall_status": "planned", "total": 2},
            },
        }

    def fake_publish_artifacts(**kwargs):
        return {"report_name": "run-2", "comparison": None}

    original_suite = module.suite_runner.run_suite
    original_publish = module.publish_runner.publish_artifacts
    module.suite_runner.run_suite = fake_run_suite
    module.publish_runner.publish_artifacts = fake_publish_artifacts
    try:
        result = module.run_pipeline(
            matrix_path=tmp_path / "matrix.json",
            templates_dir=tmp_path / "templates",
            reports_dir=tmp_path / "reports",
            report_name="run-2",
            base_url="http://127.0.0.1:2997",
            mode="prod",
            start_date="2024-05-01",
            end_date="2024-05-03",
            initial_capital=100_000_000,
            commission_rate=0.00015,
            tax_rate=0.002,
            slippage=0.001,
            timeout_seconds=30.0,
            poll_interval_seconds=2.0,
            execute=False,
            strategy_ids=None,
            allow_partial=False,
            allow_planned=False,
            require_backtest=True,
            baselines_dir=tmp_path / "baselines",
            comparisons_dir=tmp_path / "comparisons",
            baseline=None,
            promote_baseline=False,
            enforce_baseline=False,
        )
    finally:
        module.suite_runner.run_suite = original_suite
        module.publish_runner.publish_artifacts = original_publish

    assert result["assertion"]["passed"] is False
    assert result["passed"] is False


def test_pipeline_enforces_baseline_regressions_when_requested(tmp_path: Path) -> None:
    module = _load_module()
    report_dir = tmp_path / "reports" / "run-3"
    report_dir.mkdir(parents=True)
    (report_dir / "summary.json").write_text('{"overall_status":"passed"}\n', encoding="utf-8")
    (report_dir / "manifest.json").write_text('{"backtest_smoke_runs":[],"watchbot_invariant_runs":[]}\n', encoding="utf-8")

    def fake_run_suite(**kwargs):
        return {
            "report_dir": str(report_dir.resolve()),
            "summary": {
                "overall_status": "passed",
                "backtest": {"overall_status": "passed", "total": 2},
            },
        }

    def fake_publish_artifacts(**kwargs):
        return {
            "report_name": "run-3",
            "comparison": {"passed": False, "has_regressions": True},
        }

    original_suite = module.suite_runner.run_suite
    original_publish = module.publish_runner.publish_artifacts
    module.suite_runner.run_suite = fake_run_suite
    module.publish_runner.publish_artifacts = fake_publish_artifacts
    try:
        result = module.run_pipeline(
            matrix_path=tmp_path / "matrix.json",
            templates_dir=tmp_path / "templates",
            reports_dir=tmp_path / "reports",
            report_name="run-3",
            base_url="http://127.0.0.1:2997",
            mode="prod",
            start_date="2024-05-01",
            end_date="2024-05-03",
            initial_capital=100_000_000,
            commission_rate=0.00015,
            tax_rate=0.002,
            slippage=0.001,
            timeout_seconds=30.0,
            poll_interval_seconds=2.0,
            execute=False,
            strategy_ids=None,
            allow_partial=False,
            allow_planned=False,
            require_backtest=True,
            baselines_dir=tmp_path / "baselines",
            comparisons_dir=tmp_path / "comparisons",
            baseline=None,
            promote_baseline=False,
            enforce_baseline=True,
        )
    finally:
        module.suite_runner.run_suite = original_suite
        module.publish_runner.publish_artifacts = original_publish

    assert result["assertion"]["passed"] is True
    assert result["publish"]["comparison"]["passed"] is False
    assert result["passed"] is False
