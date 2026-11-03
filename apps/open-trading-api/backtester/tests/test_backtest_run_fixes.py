"""BT-FIX-RUN: reported currency, ledger, and final-date counterexamples."""
import hashlib
import json
from datetime import UTC, datetime

from kis_backtest.lean.result_formatter import parse_lean_value
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.service import LeanBacktestService


def test_won_fee_is_not_silently_zero():
    assert parse_lean_value("₩776,462.00") == 776462.0


def test_trade_cost_and_closed_net_profit_use_filled_ledger():
    result = {"orders": {"1": {"id": 1, "status": 3, "symbol": {"value": "005930"},
              "direction": 1, "quantity": -10, "price": 90, "time": "2026-10-30T00:00:00Z"}},
              "totalPerformance": {"closedTrades": [{"orderIds": [0, 1],
                  "exitTime": "2026-10-30T00:00:00Z", "profitLoss": -100, "totalFees": 3}]}}
    events = [{"orderId": 1, "status": "submitted"},
              {"orderId": 1, "status": "filled", "orderFeeAmount": 2}]
    trade = LeanBacktestService._load_trades(None, result, events)[0]
    assert (trade["fee"], trade["profit"]) == (2, -103)


def test_latest_end_date_uses_row_proof_not_elapsed_wall_clock(tmp_path):
    store = HistoricalCandleStore(tmp_path, "http://never-called")
    path = store.root / "krx/D/005930.csv"
    path.parent.mkdir(parents=True)
    store.row_proofs.mkdir(parents=True)
    rows = []
    for day, final in [(30, True), (31, False)]:
        ts = int(datetime(2026, 10, day, tzinfo=UTC).timestamp())
        text = f"{ts},100,101,99,100,1000,kis,adjusted"
        content = hashlib.sha256(text.encode()).hexdigest()
        proof = {"coordinate": "candle-store/krx/D/005930.csv", "source": "kis", "price_basis": "adjusted",
                 "row_content_hashes": [content], "krx_finality": {content: final}}
        payload = json.dumps(proof).encode()
        proof_id = hashlib.sha256(payload).hexdigest()
        (store.row_proofs / f"{proof_id}.json").write_bytes(payload)
        row_hash = hashlib.sha256((content + proof_id).encode()).hexdigest()
        rows.append(f"{text},{proof_id},{row_hash}")
    path.write_text("\n".join(rows))
    assert store.latest_confirmed_end_date(["005930"], "1d") == "2026-10-30"

    from types import SimpleNamespace

    from fastapi.testclient import TestClient
    from lean_backend.app import create_app
    app = create_app(SimpleNamespace(data_root=tmp_path))
    with TestClient(app) as client:
        response = client.get("/api/backtest/confirmed-end-date", params={"symbols": "005930", "interval": "1d"})
    assert response.status_code == 200
    assert response.json()["data"]["end_date"] == "2026-10-30"

    # A confirmed week's Monday label is not its last final trading day.
    weekly = store.root / "krx/W/005930.csv"
    weekly.parent.mkdir(parents=True)
    stamp = int(datetime(2026, 10, 26, tzinfo=UTC).timestamp())
    text = f"{stamp},100,101,99,100,1000,kis,adjusted"
    content = hashlib.sha256(text.encode()).hexdigest()
    proof = {"coordinate": "candle-store/krx/W/005930.csv", "source": "kis", "price_basis": "adjusted",
             "row_content_hashes": [content], "krx_finality": {content: True}}
    payload = json.dumps(proof).encode()
    proof_id = hashlib.sha256(payload).hexdigest()
    (store.row_proofs / f"{proof_id}.json").write_bytes(payload)
    row_hash = hashlib.sha256((content + proof_id).encode()).hexdigest()
    weekly.write_text(f"{text},{proof_id},{row_hash}")
    assert store.latest_confirmed_end_date(["005930"], "1w") == "2026-10-30"
