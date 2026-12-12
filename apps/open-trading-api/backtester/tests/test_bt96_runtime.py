"""BT #96: container contract path, atomic support files, DELETE cancellation, local RNG."""
import asyncio
import random
import shutil
import subprocess
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import kis_backtest.codegen.session as session
import pytest
from fastapi.testclient import TestClient
from kis_backtest.lean.optimizer import ParameterGrid, ParameterSpec
from lean_backend import service as svc
from lean_backend.app import create_app
from lean_backend.historical_store import CandleStoreDataError, HistoricalCandleStore
from lean_backend.jobs import JobStore
from lean_backend.service import LeanBacktestService, append_krx_symbol_properties


def test_session_helper_reads_container_mirror(tmp_path, monkeypatch):
    # Container layout: /app/kis_backtest/codegen/session.py, no /contracts dir.
    app = tmp_path / "app"
    (app / "kis_backtest/codegen").mkdir(parents=True)
    (app / "lean_backend").mkdir()
    mirror = Path(session.__file__).resolve().parents[2] / "lean_backend/generated_us_session_contract.json"
    shutil.copy(mirror, app / "lean_backend/generated_us_session_contract.json")
    fake = app / "kis_backtest/codegen/session.py"
    fake.write_text("")
    monkeypatch.setattr(session, "__file__", str(fake))
    assert "_update_session" in session.session_helper("us", "regular", False, "5m")


def test_session_helper_missing_contract_is_explicit(tmp_path, monkeypatch):
    fake = tmp_path / "a/kis_backtest/codegen/session.py"
    fake.parent.mkdir(parents=True)
    fake.write_text("")
    monkeypatch.setattr(session, "__file__", str(fake))
    with pytest.raises(FileNotFoundError, match="us session contract"):
        session.session_helper("us", "regular", False, "5m")


def test_sample_keeps_global_rng():
    grid = ParameterGrid([ParameterSpec("a", 0, 9, 1), ParameterSpec("b", 0, 9, 1)])
    random.seed(123)
    expected = random.random()
    random.seed(123)
    first = grid.sample(5, seed=7)
    assert random.random() == expected
    assert grid.sample(5, seed=7) == first


def test_append_krx_symbol_properties_atomic(tmp_path):
    path = tmp_path / "props.csv"
    path.write_text("other,1\n")
    assert append_krx_symbol_properties(path, [{"code": "005930", "name": "S"}]) == 1
    assert path.read_text().splitlines()[0] == "other,1"
    assert [p.name for p in tmp_path.iterdir()] == ["props.csv"]


def _service(tmp_path):
    return LeanBacktestService(
        gateway=mock.Mock(), jobs=JobStore(), workspace_root=tmp_path / "ws",
        data_root=tmp_path / "data", candle_store=mock.Mock(),
    )


@pytest.mark.asyncio
async def test_support_files_prepared_one_at_a_time(tmp_path):
    service = _service(tmp_path)
    active = peak = 0

    async def body(_workspace):
        nonlocal active, peak
        active += 1
        peak = max(peak, active)
        await asyncio.sleep(0.01)
        active -= 1

    service._prepare_support_files_locked = body
    await asyncio.gather(*(service._prepare_support_files(None) for _ in range(4)))
    assert peak == 1


@pytest.mark.asyncio
async def test_delete_cancels_task_and_removes_container(tmp_path):
    service = _service(tmp_path)
    job = await service.jobs.create(
        job_id="lean-x", strategy_name="s", symbols=["AAPL"],
        start_date="2026-01-01", end_date="2026-01-31", interval="1d",
    )
    started = asyncio.Event()

    async def hang(*_a):
        started.set()
        await asyncio.sleep(60)

    service._perform_backtest = hang
    task = asyncio.create_task(service._run_job("lean-x", mock.Mock()))
    service._active_tasks["lean-x"] = task
    await started.wait()
    with mock.patch.object(svc.LeanExecutor, "_remove_container") as remove:
        assert await service.delete("lean-x") is True
    remove.assert_called_once_with(svc.lean_container_name("lean-x"))
    await asyncio.wait_for(task, 5)
    assert "lean-x" not in service._active_tasks
    assert await service.jobs.get("lean-x") is None


def test_preroll_timeout_becomes_runtime_error(tmp_path, monkeypatch):
    from lean_backend import preroll
    binary = tmp_path / "bin"
    binary.write_text("#!/bin/sh\n")
    binary.chmod(0o755)
    monkeypatch.setenv("CORE_ENGINE_PREPARE_BIN", str(binary))

    def expire(*_a, **_k):
        raise subprocess.TimeoutExpired("x", 1)

    monkeypatch.setattr(preroll.subprocess, "run", expire)
    with pytest.raises(RuntimeError, match="timed out"):
        preroll._prepare(operation="requirements")
    monkeypatch.setenv("CORE_ENGINE_PREPARE_TIMEOUT", "nan")
    with pytest.raises(RuntimeError, match="positive"):
        preroll._prepare(operation="requirements")


@pytest.mark.parametrize("error,status", [(ValueError("종목 코드를 확인하세요"), 400),
                                          (CandleStoreDataError("corrupt"), 503)])
def test_confirmed_end_date_splits_client_and_store_errors(tmp_path, monkeypatch, error, status):
    def fail(*_a, **_k):
        raise error

    monkeypatch.setattr(HistoricalCandleStore, "latest_confirmed_end_date", fail)
    with TestClient(create_app(SimpleNamespace(data_root=tmp_path))) as client:
        response = client.get("/api/backtest/confirmed-end-date", params=dict(symbols="AAPL"))
    assert response.status_code == status


def test_job_store_warns_on_corrupt_json_and_persists_atomically(tmp_path, caplog):
    (tmp_path / "bad.json").write_text("{not json")
    with caplog.at_level("WARNING"):
        store = JobStore(tmp_path)
    assert "bad.json" in caplog.text
    asyncio.run(store.create(job_id="j1", strategy_name="s", symbols=["A"],
                             start_date="2026-01-01", end_date="2026-01-02", interval="1d"))
    names = sorted(p.name for p in tmp_path.iterdir())
    assert names == ["bad.json", "j1.json"]
