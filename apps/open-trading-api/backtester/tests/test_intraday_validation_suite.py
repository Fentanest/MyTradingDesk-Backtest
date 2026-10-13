from __future__ import annotations

import importlib.util
from pathlib import Path


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
SCRIPT = BACKTESTER_ROOT / "validation" / "run_intraday_validation_suite.py"
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
MATRIX_PATH = BACKTESTER_ROOT / "validation" / "intraday_preset_matrix.json"


def _load_module():
    spec = importlib.util.spec_from_file_location("intraday_validation_suite", SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_validation_suite_writes_dry_run_artifacts(tmp_path: Path) -> None:
    module = _load_module()

    result = module.run_suite(
        matrix_path=MATRIX_PATH,
        templates_dir=TEMPLATES_DIR,
        reports_dir=tmp_path,
        report_name="suite-dry-run",
        base_url="http://127.0.0.1:2997",
        mode="prod",
        start_date="2024-05-01",
        end_date="2024-05-03",
        initial_capital=100_000_000,
        commission_rate=0.00015,
        tax_rate=0.002,
        slippage=0.001,
        timeout_seconds=1.0,
        poll_interval_seconds=0.0,
        execute=False,
        strategy_ids={"opening_range_breakout_15m"},
    )

    report_dir = Path(result["report_dir"])
    assert report_dir.name == "suite-dry-run"
    assert (report_dir / "manifest.json").exists()
    assert (report_dir / "backtest.json").exists()
    assert (report_dir / "summary.json").exists()
    assert result["summary"]["backtest"]["overall_status"] == "planned"


def test_validation_suite_passes_execute_flag_into_runners(tmp_path: Path) -> None:
    module = _load_module()

    original_backtest_execute = module.backtest_runner.execute_plan

    def fake_backtest_execute(plan, *, timeout_seconds, poll_interval_seconds):
        return {
            "executed_runs": [
                {
                    "strategy_id": plan["backtest_smoke_runs"][0]["strategy_id"],
                    "job_id": "bt-1",
                    "state": "completed",
                    "result": {"success": True},
                }
            ]
        }

    module.backtest_runner.execute_plan = fake_backtest_execute
    try:
        result = module.run_suite(
            matrix_path=MATRIX_PATH,
            templates_dir=TEMPLATES_DIR,
            reports_dir=tmp_path,
            report_name="suite-execute",
            base_url="http://127.0.0.1:2997",
            mode="prod",
            start_date="2024-05-01",
            end_date="2024-05-03",
            initial_capital=100_000_000,
            commission_rate=0.00015,
            tax_rate=0.002,
            slippage=0.001,
            timeout_seconds=1.0,
            poll_interval_seconds=0.0,
            execute=True,
            strategy_ids={"opening_range_breakout_15m"},
        )
    finally:
        module.backtest_runner.execute_plan = original_backtest_execute

    assert result["summary"]["backtest"]["overall_status"] == "passed"
    assert result["summary"]["overall_status"] == "passed"
