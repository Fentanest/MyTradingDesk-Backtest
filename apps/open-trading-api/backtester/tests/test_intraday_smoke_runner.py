from __future__ import annotations

import importlib.util
from pathlib import Path

import httpx

from intraday_validation_test_support import load_intraday_validation_matrix
from validation.build_intraday_execution_manifest import build_manifest


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
RUNNER_SCRIPT = BACKTESTER_ROOT / "validation" / "run_intraday_smoke_manifest.py"


def _load_runner_module():
    spec = importlib.util.spec_from_file_location("intraday_smoke_runner", RUNNER_SCRIPT)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_intraday_smoke_runner_builds_schema_valid_payloads() -> None:
    runner = _load_runner_module()
    manifest = build_manifest(load_intraday_validation_matrix(), TEMPLATES_DIR)

    plan = runner.build_smoke_plan(
        manifest,
        base_url="http://127.0.0.1:2997",
        mode="prod",
        start_date="2024-05-01",
        end_date="2024-05-03",
        initial_capital=100_000_000,
        commission_rate=0.00015,
        tax_rate=0.002,
        slippage=0.001,
    )

    assert plan["backtest_smoke_runs"]
    for run in plan["backtest_smoke_runs"]:
        payload = run["payload"]
        assert payload["strategy_id"] == run["strategy_id"]
        assert payload["interval"] == run["signal_timeframe"]
        assert payload["mode"] == "prod"
        assert payload["symbols"]
        assert payload["start_date"] == "2024-05-01"
        assert payload["end_date"] == "2024-05-03"
        assert run["run_url"].endswith("/api/backtest/run?mode=prod")
        assert "curl -sS -X POST" in run["curl"]
        assert run["effective_costs"]["commission_rate"] == payload["commission_rate"]
        assert run["effective_costs"]["tax_rate"] == payload["tax_rate"]
        assert run["effective_costs"]["slippage"] == payload["slippage"]


def test_intraday_smoke_runner_prefers_manifest_cost_defaults() -> None:
    runner = _load_runner_module()
    manifest = {
        "version": "test",
        "description": "test manifest",
        "backtest_smoke_runs": [
            {
                "strategy_id": "opening_range_breakout_15m",
                "signal_timeframe": "15m",
                "symbols": ["005930"],
                "checks": ["time_window_guard resolves"],
                "execution_costs_pct": {
                    "commission_rate_pct": 0.015,
                    "tax_rate_pct": 0.2,
                    "slippage_rate_pct": 0.1,
                },
                "backtest_costs": {
                    "commission_rate": 0.00015,
                    "tax_rate": 0.002,
                    "slippage": 0.001,
                },
            }
        ],
        "watchbot_invariant_runs": [],
    }
    plan = runner.build_smoke_plan(
        manifest,
        base_url="http://127.0.0.1:2997",
        mode="prod",
        start_date="2024-05-01",
        end_date="2024-05-03",
        initial_capital=100_000_000,
        commission_rate=0.5,
        tax_rate=0.6,
        slippage=0.7,
    )

    payload = plan["backtest_smoke_runs"][0]["payload"]
    assert payload["commission_rate"] == 0.00015
    assert payload["tax_rate"] == 0.002
    assert payload["slippage"] == 0.001


def test_intraday_smoke_runner_execute_flow_collects_completed_result() -> None:
    runner = _load_runner_module()
    manifest = {
        "version": "test",
        "description": "test manifest",
        "backtest_smoke_runs": [
            {
                "strategy_id": "opening_range_breakout_15m",
                "signal_timeframe": "15m",
                "symbols": ["005930"],
                "checks": ["time_window_guard resolves"],
            }
        ],
        "watchbot_invariant_runs": [],
    }
    plan = runner.build_smoke_plan(
        manifest,
        base_url="http://127.0.0.1:2997",
        mode="prod",
        start_date="2024-05-01",
        end_date="2024-05-03",
        initial_capital=100_000_000,
        commission_rate=0.00015,
        tax_rate=0.002,
        slippage=0.001,
    )

    def handler(request: httpx.Request) -> httpx.Response:
        path = request.url.path
        if path == "/api/backtest/run":
            return httpx.Response(200, json={"success": True, "job_id": "job-1", "status": "running"})
        if path == "/api/backtest/job-1/status":
            return httpx.Response(200, json={"success": True, "data": {"state": "completed"}})
        if path == "/api/backtest/job-1/result":
            return httpx.Response(200, json={"success": True, "data": {"summary": {"total_return_pct": 1.23}}})
        raise AssertionError(f"unexpected path: {path}")

    original_client = runner.httpx.Client

    class _MockClient:
        def __init__(self, *args, **kwargs):
            # runner.httpx is the imported global module.  Once Client is
            # patched, calling httpx.Client here would recurse into ourselves.
            self._client = original_client(transport=httpx.MockTransport(handler))

        def post(self, *args, **kwargs):
            return self._client.post(*args, **kwargs)

        def get(self, *args, **kwargs):
            return self._client.get(*args, **kwargs)

        def close(self):
            self._client.close()

    runner.httpx.Client = _MockClient
    try:
        result = runner.execute_plan(plan, timeout_seconds=1.0, poll_interval_seconds=0.0)
    finally:
        runner.httpx.Client = original_client

    assert result["executed_runs"][0]["job_id"] == "job-1"
    assert result["executed_runs"][0]["state"] == "completed"
    assert result["executed_runs"][0]["result"]["data"]["summary"]["total_return_pct"] == 1.23
