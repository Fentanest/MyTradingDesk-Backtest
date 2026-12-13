"""S2-C: LEAN monthly/yearly returns, holding metrics, open positions and POST /cancel."""
import asyncio
from datetime import UTC, datetime
from types import SimpleNamespace

from lean_app_client_test_support import build_test_client
from lean_backend import service as service_module
from lean_backend import shared_metrics
from lean_backend.jobs import JobStore
from lean_backend.service import LeanBacktestService


def test_period_returns_use_prior_period_end_and_initial_capital_for_the_first():
    curve = {"2024-01-10": 110.0, "2024-01-31": 120.0, "2024-02-15": 90.0, "2025-01-02": 99.0}
    out = shared_metrics.compute_period_returns(curve, 100.0, "krx")
    assert [(r["year"], r["month"], r["return_pct"], r["start_equity"], r["end_equity"]) for r in out["monthly_returns"]] == [
        (2024, 1, 20.0, 100.0, 120.0), (2024, 2, -25.0, 120.0, 90.0), (2025, 1, 10.0, 90.0, 99.0)]
    assert [(r["year"], r["return_pct"]) for r in out["yearly_returns"]] == [(2024, -10.0), (2025, 10.0)]


def test_period_returns_bucket_minutes_by_market_zone_and_guard_nonpositive_base():
    # 2024-01-31 23:30 ET is already Feb 1 in KST but still January for a US market.
    key = "2024-01-31T23:30:00-05:00"
    assert shared_metrics.compute_period_returns({key: 101.0}, 100.0, "us")["monthly_returns"][0]["month"] == 1
    assert shared_metrics.compute_period_returns({key: 101.0}, 100.0, "krx")["monthly_returns"][0]["month"] == 2
    zero = shared_metrics.compute_period_returns({"2024-01-31": 5.0}, 0.0, "krx")
    assert zero["monthly_returns"][0]["return_pct"] == 0.0
    assert shared_metrics.compute_period_returns({}, 100.0) == {"monthly_returns": [], "yearly_returns": []}


def test_holding_metrics_are_null_without_closed_trades_and_average_otherwise():
    assert shared_metrics.compute_holding_metrics([{"direction": "Buy"}]) == {"avg_holding_bars": None, "avg_holding_days": None}
    out = shared_metrics.compute_holding_metrics(
        [{"holding_bars": 2, "holding_days": 2.0}, {"holding_bars": 5, "holding_days": 3.5}, {"direction": "Buy"}])
    assert out == {"avg_holding_bars": 3.5, "avg_holding_days": 2.75}


def _order(oid, direction, qty, price, when):
    return {"id": oid, "status": 3, "symbol": {"value": "005930"}, "direction": direction, "quantity": qty,
            "price": price, "time": when, "lastFillTime": when}


def test_sell_trade_records_entry_time_and_holding_and_buy_does_not():
    orders = [_order(1, 0, 10, 100, "2024-01-02T00:00:00Z"), _order(2, 1, -10, 110, "2024-01-05T00:00:00Z")]
    closed = [{"orderIds": [1, 2], "entryTime": "2024-01-02T00:00:00Z", "exitTime": "2024-01-05T00:00:00Z",
               "profitLoss": 100, "totalFees": 0}]
    epochs = [datetime(2024, 1, d, tzinfo=UTC).timestamp() for d in (2, 3, 4, 5)]
    service = LeanBacktestService.__new__(LeanBacktestService)
    buy, sell = service._load_trades({"orders": orders, "totalPerformance": {"closedTrades": closed}},
                                     interval="1d", market="krx", bar_epochs=epochs)
    assert "entry_time" not in buy
    assert (sell["entry_time"], sell["holding_days"], sell["holding_bars"]) == ("2024-01-02", 3.0, 3)


def test_open_positions_use_remaining_quantity_weighted_cost_and_last_close(tmp_path):
    orders = [_order(1, 0, 10, 100, "2024-01-02T00:00:00Z"), _order(2, 0, 10, 120, "2024-01-03T00:00:00Z"),
              _order(3, 1, -5, 130, "2024-01-04T00:00:00Z")]
    csv = tmp_path / "equity" / "krx" / "daily" / "005930.csv"
    csv.parent.mkdir(parents=True)
    csv.write_text("20240102 00:00:00,1,1,1,100,1\n20240103 00:00:00,1,1,1,120,1\n20240104 00:00:00,1,1,1,150,1\n")
    epochs = [datetime(2024, 1, d, tzinfo=UTC).timestamp() for d in (2, 3, 4)]
    service = LeanBacktestService.__new__(LeanBacktestService)
    request = SimpleNamespace(interval="1d", start_date="2024-01-02", end_date="2024-01-04")
    [pos] = service._load_open_positions({"orders": orders}, SimpleNamespace(data_dir=tmp_path), request, "krx", epochs)
    assert (pos["symbol"], pos["quantity"], pos["avg_entry_price"], pos["mark_price"]) == ("005930", 15, 110.0, 150.0)
    assert (pos["market_value"], pos["unrealized_pnl"], pos["unrealized_pnl_pct"]) == (2250.0, 600.0, 36.36)
    assert (pos["entry_time"], pos["holding_bars"], pos["holding_days"]) == ("2024-01-02", 2, 2.0)
    # fully closed -> no open position
    orders[2] = _order(3, 1, -20, 130, "2024-01-04T00:00:00Z")
    assert service._load_open_positions({"orders": orders}, SimpleNamespace(data_dir=tmp_path), request, "krx", epochs) == []


def _service_with_jobs(tmp_path):
    service = LeanBacktestService.__new__(LeanBacktestService)
    service.jobs = JobStore(tmp_path)
    service._active_tasks = {}
    service.workspace_root = tmp_path
    service.data_root = tmp_path
    return service


def _create(service, job_id, state):
    async def go():
        await service.jobs.create(job_id=job_id, strategy_name="s", symbols=["005930"], start_date="2024-01-01",
                                  end_date="2024-01-31", interval="1d")
        if state != "queued":
            await service.jobs.update(job_id, state=state, result={"x": 1} if state == "completed" else None)
    asyncio.run(go())


def test_cancel_route_cancels_running_job_stops_task_and_container(tmp_path, monkeypatch):
    removed = []
    monkeypatch.setattr(service_module.LeanExecutor, "_remove_container", staticmethod(removed.append))
    service = _service_with_jobs(tmp_path)
    _create(service, "lean-run", "running")

    async def go():
        task = asyncio.create_task(asyncio.sleep(60))
        service._active_tasks["lean-run"] = task
        outcome = await service.cancel("lean-run")
        await asyncio.sleep(0)
        return outcome, task.cancelled()
    assert asyncio.run(go()) == ("cancelled", True)
    assert removed == [service_module.lean_container_name("lean-run")]
    status = asyncio.run(service.get_status("lean-run"))
    assert status["state"] == "cancelled" and "취소" in status["logs"][-1]

    resp = build_test_client(service).post("/api/backtest/lean-run/cancel")
    assert resp.status_code == 409  # already cancelled, state kept
    assert asyncio.run(service.get_status("lean-run"))["state"] == "cancelled"
    # 컨테이너 강제 종료 뒤 늦게 도착한 failed/completed 갱신이 cancelled 를 덮어쓰지 않는다.
    asyncio.run(service.jobs.update("lean-run", state="failed", error="docker exited 137"))
    asyncio.run(service.jobs.update("lean-run", state="completed", result={"x": 1}))
    after = asyncio.run(service.get_status("lean-run"))
    assert after["state"] == "cancelled" and after["error"] is None


def test_cancel_route_200_404_409_and_completed_job_is_untouched(tmp_path, monkeypatch):
    monkeypatch.setattr(service_module.LeanExecutor, "_remove_container", staticmethod(lambda name: None))
    service = _service_with_jobs(tmp_path)
    _create(service, "lean-q", "queued")
    _create(service, "lean-done", "completed")
    _create(service, "lean-bad", "failed")
    client = build_test_client(service)
    ok = client.post("/api/backtest/lean-q/cancel")
    assert ok.status_code == 200 and ok.json() == {"success": True, "job_id": "lean-q", "status": "cancelled"}
    assert client.post("/api/backtest/nope/cancel").status_code == 404
    for job_id, state in (("lean-done", "completed"), ("lean-bad", "failed")):
        assert client.post(f"/api/backtest/{job_id}/cancel").status_code == 409
        assert asyncio.run(service.get_status(job_id))["state"] == state
    assert asyncio.run(service.get_result("lean-done")) == {"x": 1}
