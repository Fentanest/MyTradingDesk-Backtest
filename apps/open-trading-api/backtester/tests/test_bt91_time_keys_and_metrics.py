"""BT #91: one market-offset ISO key across the four LEAN curve paths, and Rust-equal shared metrics."""
import json
import math
from datetime import UTC, datetime
from types import SimpleNamespace

import pytest
from kis_backtest.benchmark import RESULT_BENCHMARKS, resolve_result_benchmark
from kis_backtest.report.components.summary import _get_extended_metrics
from lean_backend import shared_metrics
from lean_backend.service import LeanBacktestService, format_market_time_key

# 2026-11-01 US fall-back: 01:05/01:30 ET happen twice (EDT -04:00, then EST -05:00).
FOLD_UTC = [datetime(2026, 11, 1, h, m, tzinfo=UTC) for h, m in ((5, 5), (5, 30), (6, 5), (6, 30))]
FOLD_KEYS = ["2026-11-01T01:05:00-04:00", "2026-11-01T01:30:00-04:00",
             "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-05:00"]
service = LeanBacktestService.__new__(LeanBacktestService)


def test_format_market_time_key_by_interval_and_market():
    assert format_market_time_key(datetime(2026, 3, 4, 0, 5, tzinfo=UTC), "5m", "krx") == "2026-03-04T09:05:00+09:00"
    assert format_market_time_key(datetime(2026, 3, 4, 9, 5), "5m", "krx") == "2026-03-04T09:05:00+09:00"
    assert format_market_time_key(datetime(2026, 3, 4, 0, 5, tzinfo=UTC).timestamp(), "1d", "us") == "2026-03-04"
    assert [format_market_time_key(dt, "5m", "us") for dt in FOLD_UTC] == FOLD_KEYS


def test_four_curve_paths_keep_the_dst_fall_back_instants_apart(tmp_path):
    epochs = [int(dt.timestamp()) for dt in FOLD_UTC]
    bar_dir = tmp_path / "project" / "backtests"
    bar_dir.mkdir(parents=True)
    (bar_dir / "bar_equity.json").write_text(json.dumps([[e, 100.0 + i] for i, e in enumerate(epochs)]))
    lean_run = SimpleNamespace(project=SimpleNamespace(project_dir=tmp_path / "project"))
    bar = service._load_bar_equity_curve(lean_run, "5m", None, "us")
    chart = {"charts": {"Strategy Equity": {"series": {"Equity": {"values": [[e, 0, 0, 0, 100.0 + i] for i, e in enumerate(epochs)]}}}}}
    equity = service._load_equity_curve(chart, "5m", None, "us")
    csv = tmp_path / "equity" / "usa" / "minute" / "aapl.csv"
    csv.parent.mkdir(parents=True)
    csv.write_text("\n".join(f"20261101 {t},1,1,1,{100 + i},1" for i, t in enumerate(("01:05", "01:30", "01:05", "01:30"))))
    symbol = service._load_symbol_curves(workspace=SimpleNamespace(data_dir=tmp_path), market="us", symbols=["AAPL"],
                                         interval="5m", start_date="2026-11-01", end_date="2026-11-01", initial_capital=100.0)
    orders = {str(i): {"id": i, "status": 3, "symbol": {"value": "AAPL"}, "direction": 0, "quantity": 1, "price": 1,
                       "time": dt.strftime("%Y-%m-%dT%H:%M:%SZ")} for i, dt in enumerate(FOLD_UTC)}
    trades = service._load_trades({"orders": orders}, interval="5m", market="us")
    assert list(bar) == list(equity) == list(symbol["AAPL"]) == [t["time"] for t in trades] == FOLD_KEYS


def test_bar_equity_legacy_naive_labels_still_load(tmp_path):
    bar_dir = tmp_path / "backtests"
    bar_dir.mkdir()
    (bar_dir / "bar_equity.json").write_text(json.dumps([["20260304 09:05", 100.0]]))
    lean_run = SimpleNamespace(project=SimpleNamespace(project_dir=tmp_path))
    assert list(service._load_bar_equity_curve(lean_run, "5m", None, "krx")) == ["2026-03-04T09:05:00+09:00"]


def test_shared_metrics_sort_curve_by_epoch_not_lexicographically():
    curve = {FOLD_KEYS[3]: 100.4, FOLD_KEYS[2]: 100.3, FOLD_KEYS[1]: 100.2, FOLD_KEYS[0]: 100.1}
    assert [key for key, _ in shared_metrics.sorted_curve_items(curve)] == FOLD_KEYS
    assert shared_metrics.compute(curve, 100.0, "5m", market="us")["basic"]["end_equity"] == 100.4


@pytest.mark.parametrize("market,venue,window,minutes", [
    ("krx", "krx", None, 390.0), ("krx", "nxt", None, 720.0), ("krx", "unified", None, 720.0),
    ("us", "us", "regular", 960.0), ("us", "us", "daytime", 1440.0)])
def test_stream_minutes_and_annualization_match_rust(market, venue, window, minutes):
    assert shared_metrics.stream_minutes_per_day(market, venue, window) == minutes
    assert shared_metrics.periods_per_year("5m", minutes) == 252.0 * (minutes / 5)
    assert shared_metrics.periods_per_year("1d", minutes) == 252.0


def test_sortino_uses_full_sample_downside_with_mar_zero():
    values = [100.0, 110.0, 99.0, 108.9]  # returns +10%, -10%, +10%
    rets = [0.1, -0.1, 0.1]
    expected = (sum(rets) / 3) / math.sqrt(0.01 / 3) * math.sqrt(252.0)
    got = shared_metrics.compute({f"2024-01-0{i + 1}": v for i, v in enumerate(values)}, 100.0, "1d")["risk"]["sortino_ratio"]
    assert got == round(expected, 4)


def test_drawdown_recovery_none_zero_and_bars():
    assert shared_metrics.drawdown_recovery([100.0, 110.0, 120.0]) == 0.0
    assert shared_metrics.drawdown_recovery([100.0]) == 0.0
    assert shared_metrics.drawdown_recovery([100.0, 120.0, 90.0, 95.0, 121.0]) == 2.0
    assert shared_metrics.drawdown_recovery([100.0, 120.0, 90.0, 95.0]) is None
    unrecovered = {f"2024-01-0{i + 1}": v for i, v in enumerate([100.0, 120.0, 90.0])}
    assert shared_metrics.compute(unrecovered, 100.0, "1d")["other"]["drawdown_recovery"] is None


def test_summary_shows_unrecovered_drawdown_and_none_benchmark_stats_safely():
    def ext(stats):
        return _get_extended_metrics(SimpleNamespace(raw_statistics=stats, win_rate=0, loss_rate=0, average_win=0, average_loss=0))

    assert ext({"Drawdown Recovery": None, "Alpha": None})["drawdown_recovery"] == "미복구"
    assert ext({"Drawdown Recovery": None, "Alpha": None})["alpha"] == "-"
    assert ext({"Drawdown Recovery": "12"})["drawdown_recovery"] == "12일"
    assert ext({})["drawdown_recovery"] == "-"


def test_result_benchmark_three_way_mapping():
    kosdaq = {"000250": "KOSDAQ", "035720": "KOSDAQ", "005930": "KOSPI"}
    assert resolve_result_benchmark("us", ["AAPL"], None)["id"] == "spx"
    assert resolve_result_benchmark("krx", ["000250", "035720"], kosdaq) == RESULT_BENCHMARKS["kosdaq"]
    assert RESULT_BENCHMARKS["kosdaq"]["source"] == "candle-store/index/krx/D/301.csv"
    assert resolve_result_benchmark("krx", ["000250", "005930"], kosdaq)["id"] == "kospi"  # mixed
    assert resolve_result_benchmark("krx", ["000250", "999999"], kosdaq)["id"] == "kospi"  # unknown
    assert resolve_result_benchmark("krx", ["005930"], None)["id"] == "kospi"
