"""Explicit offline E2E: RUN_REAL_LEAN_E2E=1 pytest this file.

KR/US x daily/minute generated algorithms run through the installed LEAN image
(no network, synthetic inputs only) and are loaded by the service result path.
US minute includes the 2026-11-01 DST fall-back interval.
Deliberately outside default ``test_`` discovery; never downloads an image.
"""
import ast
import os
import subprocess
from datetime import date
from pathlib import Path

import pytest
import yaml
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.lean.executor import (
    DEFAULT_LEAN_IMAGE,
    LeanExecutor,
    lean_container_name,
)
from lean_backend.costs import ResolvedCosts
from lean_backend.schemas import BacktestRunRequest
from lean_service_service_builder_support import build_test_service

CASES = {
    "krx_daily": dict(market="krx", interval="1d", symbol="005930", start="2026-10-29", end="2026-11-03"),
    "krx_minute": dict(market="krx", interval="1m", symbol="005930", start="2026-10-29", end="2026-10-29"),
    "us_daily": dict(market="us", interval="1d", symbol="AAPL", start="2026-10-29", end="2026-11-03"),
    "us_minute_fold": dict(market="us", interval="1m", symbol="AAPL", start="2026-10-30", end="2026-11-02"),
}


def _strategy():
    document = {
        "version": "1.2",
        "metadata": {"name": "lean real e2e"},
        "strategy": {
            "id": "lean_real_e2e",
            "indicators": [],
            "entry": {"logic": "AND", "conditions": [
                {"indicator": "close", "operator": "greater_than", "value": 0}]},
        },
    }
    return StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})


def _copy_support(data_dir: Path, image_id: str) -> None:
    for relative in ("symbol-properties/symbol-properties-database.csv",
                     "market-hours/market-hours-database.json"):
        copied = subprocess.run(
            ["docker", "run", "--rm", "--network", "none", "--read-only", "--cpus", "1",
             "--memory", "128m", "--pids-limit", "32", "--entrypoint", "/bin/cat",
             image_id, "/Lean/Data/" + relative],
            capture_output=True, timeout=30, check=True,
        )
        target = data_dir / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(copied.stdout)
    # Synthetic KRX instrument metadata (offline; no operational catalog).
    props = data_dir / "symbol-properties/symbol-properties-database.csv"
    with props.open("a", encoding="utf-8") as stream:
        stream.write("\nkrx,005930,equity,SYNTHETIC,KRW,1,1,1,005930,1,1,1\n")


def _write_inputs(workspace, case):
    market, interval, symbol = case["market"], case["interval"], case["symbol"]
    store = "krx" if market == "krx" else "usa"
    if interval == "1d":
        rows = {
            "krx": [
                "20261029 00:00:00,100,102,99,101,1000",
                "20261030 00:00:00,101,103,100,102,1100",
                "20261102 00:00:00,102,106,101,105,1200",
                "20261103 00:00:00,105,107,103,104,1300",
            ],
            "us": [
                "20261029 00:00:00,10,10.5,9.8,10.1,1000",
                "20261030 00:00:00,10.1,10.6,10.0,10.4,1100",
                "20261102 00:00:00,10.4,10.9,10.3,10.8,1200",
                "20261103 00:00:00,10.8,11.0,10.6,10.7,1300",
            ],
        }[market]
        path = workspace.data_dir / "equity" / store / "daily" / f"{symbol.lower()}.csv"
    else:
        if market == "krx":
            rows = [
                f"20261029 {9 + i // 60:02d}:{i % 60:02d},"
                f"{100 + i * 0.05:.2f},{101 + i * 0.05:.2f},{99 + i * 0.05:.2f},"
                f"{100.2 + i * 0.05:.2f},{1000 + i}"
                for i in range(60)
            ]
        else:
            rows = []
            # 2026-10-30 and 2026-11-02 regular sessions.
            for day, minute_start, count in (("20261030", 9 * 60 + 30, 30),
                                             ("20261102", 9 * 60 + 30, 60)):
                for index in range(count):
                    minute = minute_start + index
                    close = 10.0 + (len(rows)) * 0.01
                    rows.append(
                        f"{day} {minute // 60:02d}:{minute % 60:02d},"
                        f"{close - 0.1:.2f},{close + 0.2:.2f},{close - 0.2:.2f},{close:.2f},1000"
                    )
            # 2026-11-01 DST fall-back interval (America/New_York).
            fold = [
                ("00:30", 10.1), ("01:05", 10.2), ("01:30", 10.3), ("01:50", 10.35),
                ("02:05", 10.4), ("02:30", 10.45), ("03:00", 10.5),
            ]
            rows.extend(
                f"20261101 {stamp},{close - 0.1:.2f},{close + 0.2:.2f},{close - 0.2:.2f},{close:.2f},1000"
                for stamp, close in fold
            )
            rows.sort(key=lambda line: line[:13])
        path = workspace.data_dir / "equity" / store / "minute" / f"{symbol.lower()}.csv"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(rows) + "\n", encoding="utf-8")


def _cleanup_output(image_id: str, tmp_path: Path) -> None:
    """Remove the root-owned files LEAN writes into the bind-mounted results dir."""
    if not (tmp_path / "svc").exists():
        return
    subprocess.run(
        ["docker", "run", "--rm", "--network", "none", "--read-only",
         "-v", f"{tmp_path}:/cleanup", "--entrypoint", "/bin/sh", image_id,
         "-c", "rm -rf /cleanup/svc"],
        capture_output=True, timeout=30, check=True,
    )


def _run_generated_lean_cases(tmp_path, service, schema, image_id):
    for name, case in CASES.items():
        market, interval, symbol = case["market"], case["interval"], case["symbol"]
        start, end = case["start"], case["end"]
        run_id = f"bt146-{name.replace('_', '-')}-{os.getpid()}"
        workspace = service._prepare_workspace(run_id)
        _copy_support(workspace.data_dir, image_id)
        _write_inputs(workspace, case)
        currency = "KRW" if market == "krx" else "USD"
        capital = 10_000_000 if market == "krx" else 100_000
        config = CodeGenConfig(
            market=market,
            session="regular" if market == "us" and interval == "1m" else None,
            interval=interval,
            benchmark_symbol=None,
            krx_instruments={symbol: {"market": "KOSPI", "product": "STOCK"}}
            if market == "krx" else None,
            currency=currency,
            commission_rate=0.00015,
            tax_rate=0.002,
            initial_capital=capital,
            data_start_date=start,
        )
        code = LeanCodeGenerator(schema, config).generate([symbol], start, end, capital)
        ast.parse(code)
        compile(code, f"<{name}>", "exec")
        request = BacktestRunRequest(
            strategy_id="lean_real_e2e",
            symbols=[symbol],
            start_date=start,
            end_date=end,
            interval=interval,
            market="kr" if market == "krx" else "us",
            session="regular" if market == "us" and interval == "1m" else None,
            initial_capital=capital,
        )
        costs = ResolvedCosts(
            broker=None,
            commission_input=None,
            commission_rates={symbol: 0.00015},
            slippage=0.0,
            tax_rate_input=None,
            sell_tax_schedule={symbol: [
                {"from": "0000-01-01", "to": "9999-12-31", "securities_tax": 0.002, "rural_tax": 0.0}
            ]},
            fee_schedule="test",
            us_sell_fees=None,
            currency=currency,
        )
        project = service._materialize_project(
            workspace, run_id, request, market, currency,
            yaml.safe_dump({"synthetic": True}), code, costs,
        )
        try:
            lean_run = LeanExecutor.run(project, False, 180)
        finally:
            LeanExecutor._remove_container(lean_container_name(run_id))
        print(f"LEAN_REAL_RUN {name} code_sha_ok result={lean_run.success} output={lean_run.output_dir}", flush=True)
        assert lean_run.success
        result_json = lean_run.load_result()
        assert result_json and lean_run.get_statistics(), result_json
        bar_curve = service._load_bar_equity_curve(
            lean_run, interval, date.fromisoformat(start),
            "krx" if market == "krx" else "us",
        )
        assert bar_curve, f"{name}: bar_equity curve missing"
        if name == "us_minute_fold":
            fold_keys = [key for key in bar_curve if key.startswith("2026-11-01T")]
            assert any(key.endswith("-04:00") for key in fold_keys), fold_keys
            assert any(key.endswith("-05:00") for key in fold_keys), fold_keys
        payload = service._format_result(
            lean_run, "lean_real_e2e", request,
            "krx" if market == "krx" else "us", workspace, costs,
        )
        assert payload["equity_curve"], f"{name}: equity curve missing"
        assert payload["final_capital"] > 0, f"{name}: final capital missing"
        assert payload["metrics"]["shared"], f"{name}: shared metrics missing"
        print(
            f"LEAN_REAL_OK {name} points={len(bar_curve)} keys={list(bar_curve)} "
            f"final={payload['final_capital']:.2f} trades={payload['trades_count']}",
            flush=True,
        )


def test_generated_lean_backtests_complete_through_real_lean(tmp_path):
    if os.environ.get("RUN_REAL_LEAN_E2E") != "1":
        pytest.skip("explicit offline LEAN E2E opt-in")
    inspected = subprocess.run(
        ["docker", "image", "inspect", DEFAULT_LEAN_IMAGE, "--format", "{{.Id}}"],
        capture_output=True, text=True, timeout=30, check=True,
    )
    image_id = inspected.stdout.strip()
    try:
        service = build_test_service(tmp_path / "svc", gateway=object())
        _run_generated_lean_cases(tmp_path, service, _strategy(), image_id)
    finally:
        _cleanup_output(image_id, tmp_path)
