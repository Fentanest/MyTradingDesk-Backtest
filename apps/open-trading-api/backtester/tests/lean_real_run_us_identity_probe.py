"""Explicit offline E2E: RUN_REAL_LEAN_E2E=1 pytest this file.

US ``by-id`` identity-map fixture carrying ``valid_to_basis =
"form25_rule_10d"`` flows through ``HistoricalCandleStore`` into the installed
LEAN image (no network, synthetic inputs only). Deliberately outside default
``test_`` discovery; never downloads an image.
"""
import ast
import asyncio
import json
import os
import subprocess
from datetime import UTC, date, datetime
from pathlib import Path

import httpx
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
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.schemas import BacktestRunRequest
from lean_backend.service import write_equity_csv
from lean_backend.us_identity import UsSecurityKey, collect_identity_warnings
from lean_service_service_builder_support import build_test_service

SYMBOL = "AAPL"
START = "2026-10-29"
END = "2026-11-03"


def _strategy_document():
    return {
        "version": "1.2",
        "metadata": {"name": "us identity valid_to_basis e2e"},
        "strategy": {
            "id": "us_identity_valid_to_basis_e2e",
            "indicators": [],
            "entry": {
                "logic": "AND",
                "conditions": [
                    {"indicator": "close", "operator": "greater_than", "value": 0}
                ],
            },
        },
    }


def _daily_ts(day: date) -> int:
    return int(datetime(day.year, day.month, day.day, tzinfo=UTC).timestamp())


def _write_us_identity_fixture(data_root: Path) -> str:
    key = UsSecurityKey.issue(SYMBOL, "NAS", None, None, None, 1).as_str()
    marker = data_root / "candle-store" / "us" / ".layout-marker.json"
    marker.parent.mkdir(parents=True, exist_ok=True)
    marker.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "layout_marker": "us_by_id_v1",
                "active_generation": "generation-1",
            }
        ),
        encoding="utf-8",
    )
    identity_map = data_root / "shared" / "us-identity" / "identity-map.json"
    identity_map.parent.mkdir(parents=True, exist_ok=True)
    identity_map.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "revision": 1,
                "registry_revision": "fixture-registry",
                "records": [
                    {
                        "security_key": key,
                        "symbol": SYMBOL,
                        "exchange": "NAS",
                        "cik": None,
                        "series_id": None,
                        "class_id": None,
                        "valid_from": "2026-01-01",
                        "valid_to": "2026-11-06",
                        "validity_basis": "sec_filing_proven",
                        "valid_to_basis": "form25_rule_10d",
                        "grade": "final_proven",
                        "conflict_state": "none",
                        "observed_exchange": None,
                        "first_observed_at": None,
                        "last_observed_at": None,
                        "quarantine_from": None,
                        "quarantine_to": None,
                        "rules": [],
                        "registry_status": "reuse_confirmed",
                        "evidence_urls": ["https://example.test/form25"],
                        "aliases": [],
                    }
                ],
            }
        ),
        encoding="utf-8",
    )
    rows = [
        (
            f"{_daily_ts(day)},10,10.5,9.8,10.1,1000"
            if index == 0
            else f"{_daily_ts(day)},{10 + index * 0.1:.2f},{10.6 + index * 0.1:.2f},"
            f"{10 - index * 0.1:.2f},{10.3 + index * 0.1:.2f},{1000 + index * 100}"
        )
        for index, day in enumerate(
            [date(2026, 10, 29), date(2026, 10, 30), date(2026, 11, 2), date(2026, 11, 3)]
        )
    ]
    csv_path = data_root / "candle-store" / "us" / "by-id" / "D" / f"{key}.csv"
    csv_path.parent.mkdir(parents=True, exist_ok=True)
    csv_path.write_text("\n".join(rows) + "\n", encoding="utf-8")
    return key


def _copy_support(data_dir: Path, image_id: str) -> None:
    for relative in (
        "symbol-properties/symbol-properties-database.csv",
        "market-hours/market-hours-database.json",
    ):
        copied = subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--network",
                "none",
                "--read-only",
                "--cpus",
                "1",
                "--memory",
                "128m",
                "--pids-limit",
                "32",
                "--entrypoint",
                "/bin/cat",
                image_id,
                "/Lean/Data/" + relative,
            ],
            capture_output=True,
            timeout=30,
            check=True,
        )
        target = data_dir / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(copied.stdout)


def _cleanup_output(image_id: str, tmp_path: Path) -> None:
    """Remove the root-owned files LEAN writes into the bind-mounted results dir."""
    if not (tmp_path / "svc").exists():
        return
    subprocess.run(
        [
            "docker",
            "run",
            "--rm",
            "--network",
            "none",
            "--read-only",
            "-v",
            f"{tmp_path}:/cleanup",
            "--entrypoint",
            "/bin/sh",
            image_id,
            "-c",
            "rm -rf /cleanup/svc",
        ],
        capture_output=True,
        timeout=30,
        check=True,
    )


def _offline_transport() -> httpx.MockTransport:
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(
            202,
            json={
                "status": "requested",
                "request": {"idempotency_key": "fixture-miss"},
            },
        )

    return httpx.MockTransport(handler)


def test_us_identity_valid_to_basis_completes_through_real_lean(tmp_path):
    if os.environ.get("RUN_REAL_LEAN_E2E") != "1":
        pytest.skip("explicit offline LEAN E2E opt-in")
    inspected = subprocess.run(
        ["docker", "image", "inspect", DEFAULT_LEAN_IMAGE, "--format", "{{.Id}}"],
        capture_output=True,
        text=True,
        timeout=30,
        check=True,
    )
    image_id = inspected.stdout.strip()
    service_root = tmp_path / "svc"
    data_root = service_root / "data"
    key = _write_us_identity_fixture(data_root)
    store = HistoricalCandleStore(
        data_root,
        "http://core.test",
        transport=_offline_transport(),
    )
    service = build_test_service(service_root, gateway=object(), candle_store=store)
    run_id = f"bt157-us-identity-{os.getpid()}"
    workspace = service._prepare_workspace(run_id)
    _copy_support(workspace.data_dir, image_id)
    start, end = date.fromisoformat(START), date.fromisoformat(END)

    async def load_bars():
        with collect_identity_warnings() as warnings:
            bars = await store.fetch_equity(
                market="us",
                symbol=SYMBOL,
                timeframe="D",
                start_date=start,
                end_date=end,
                execution=True,
            )
        return bars, warnings

    try:
        bars, identity_warnings = asyncio.run(load_bars())
        assert [bar.time.date() for bar in bars] == [
            date(2026, 10, 29),
            date(2026, 10, 30),
            date(2026, 11, 2),
            date(2026, 11, 3),
        ]
        assert identity_warnings == []
        write_equity_csv(
            bars,
            workspace.data_dir / "equity" / "usa" / "daily" / f"{SYMBOL.lower()}.csv",
            daily=True,
            market="us",
            periodic=True,
        )
        document = _strategy_document()
        schema = StrategyFileLoader.load_schema_with_params(
            yaml.safe_dump(document), {}
        )
        request = BacktestRunRequest(
            strategy_id="us_identity_valid_to_basis_e2e",
            yaml_content=yaml.safe_dump(document),
            symbols=[SYMBOL],
            start_date=START,
            end_date=END,
            interval="1d",
            market="us",
            venue="us",
            session="regular",
            initial_capital=100_000,
            commission_rate=0.00015,
        )
        config = CodeGenConfig(
            market="us",
            session="regular",
            interval="1d",
            benchmark_symbol=None,
            currency="USD",
            commission_rate=0.00015,
            tax_rate=0.0,
            initial_capital=100_000,
            data_start_date=START,
        )
        code = LeanCodeGenerator(schema, config).generate(
            [SYMBOL], START, END, 100_000
        )
        ast.parse(code)
        compile(code, "<bt157-us-identity>", "exec")
        costs = ResolvedCosts(
            broker=None,
            commission_input=0.00015,
            commission_rates={SYMBOL: 0.00015},
            slippage=0.0,
            tax_rate_input=None,
            sell_tax_schedule={
                SYMBOL: [
                    {
                        "from": "0000-01-01",
                        "to": "9999-12-31",
                        "securities_tax": 0.0,
                        "rural_tax": 0.0,
                    }
                ]
            },
            fee_schedule="test",
            us_sell_fees=None,
            currency="USD",
        )
        project = service._materialize_project(
            workspace,
            run_id,
            request,
            "us",
            "USD",
            yaml.safe_dump(document),
            code,
            costs,
        )
        try:
            lean_run = LeanExecutor.run(project, False, 180)
        finally:
            LeanExecutor._remove_container(lean_container_name(run_id))
        print(
            f"LEAN_REAL_US_IDENTITY key={key} "
            f"state={'completed' if lean_run.success else 'failed'} "
            f"output={lean_run.output_dir}",
            flush=True,
        )
        assert lean_run.success, lean_run.error
        result_json = lean_run.load_result()
        assert result_json and lean_run.get_statistics(), result_json
        print(
            f"LEAN_REAL_US_IDENTITY_OK points="
            f"{len(result_json.get('charts', {}))} stats="
            f"{sorted(lean_run.get_statistics())[:3]}",
            flush=True,
        )
    finally:
        _cleanup_output(image_id, tmp_path)
