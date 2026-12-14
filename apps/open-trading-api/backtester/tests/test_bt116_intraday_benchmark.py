"""BT #116: minute comparison index — resolution, session filter/label alignment, metrics."""
import hashlib
from datetime import UTC, date, datetime
from zoneinfo import ZoneInfo

import pytest
from kis_backtest.benchmark import resolve_result_benchmark
from lean_backend import result_benchmark, shared_metrics
from lean_backend.schemas import BacktestRunRequest

KST, ET = ZoneInfo("Asia/Seoul"), ZoneInfo("America/New_York")


def epoch(zone, h, m):
    return int(datetime(2026, 1, 5, h, m, tzinfo=zone).timestamp())


def write_rows(root, source, rows, basis=None):
    path = root / source
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = []
    for ts, close in rows:
        line = f"{ts},{close},{close},{close},{close},0"
        if basis:
            line += f",ls,{basis}"
            proof = "1" * 64
            content = hashlib.sha256(line.encode()).hexdigest()
            line += f",{proof}," + hashlib.sha256((content + proof).encode()).hexdigest()
        lines.append(line)
    path.write_text("\n".join(lines) + "\n")


def test_resolution_matches_rust_rules():
    kosdaq = {"247540": "KOSDAQ"}
    assert resolve_result_benchmark("krx", ["247540"], kosdaq, "5m")["source"] == "candle-store/index/krx/5m/301.csv"
    assert resolve_result_benchmark("krx", ["005930"], kosdaq, "240m", " KOSPI200 ")["source"] == "candle-store/index/krx/240m/101.csv"
    assert resolve_result_benchmark("krx", [], None, "1d")["source"] == "candle-store/index/krx/D/001.csv"
    for interval in ("1m", "5m", "240m"):
        assert resolve_result_benchmark("us", [], None, interval) is None  # no S&P 500 minutes
        assert resolve_result_benchmark("us", [], None, interval, "auto") is None
        assert resolve_result_benchmark("us", [], None, interval, "SPX") is None
    comp = resolve_result_benchmark("us", [], None, "1m", "comp")
    assert (comp["id"], comp["source"]) == ("comp", "candle-store/index/us/1m/NAS@IXIC.csv")
    for market, target in [("krx", "comp"), ("krx", "spx"), ("us", "kospi"), ("us", "ndx"), ("krx", "typo")]:
        with pytest.raises(ValueError, match="BENCHMARK_TARGET_INVALID"):
            resolve_result_benchmark(market, [], None, "1d", target)


def test_request_rejects_other_market_target():
    base = dict(strategy_id="x", start_date="2026-01-05", end_date="2026-01-05")
    assert BacktestRunRequest(**base, market="us", benchmark_target="comp").benchmark_target == "comp"
    with pytest.raises(ValueError, match="BENCHMARK_TARGET_INVALID"):
        BacktestRunRequest(**base, market="kr", benchmark_target="comp")


def test_kr_intraday_curve_filters_session_and_aligns_start_labels_to_end(tmp_path):
    identity = resolve_result_benchmark("krx", [], None, "5m")
    write_rows(tmp_path, identity["source"], [
        (epoch(KST, 9, 0), 100), (epoch(KST, 9, 5), 101), (epoch(KST, 15, 25), 102),
        (epoch(KST, 15, 30), 103), (epoch(KST, 15, 31), 103), (epoch(KST, 15, 32), 103),
    ])
    curve = result_benchmark.load_intraday(tmp_path, "krx", "5m", date(2026, 1, 5), date(2026, 1, 5), identity)
    assert curve == {"2026-01-05T09:05:00+09:00": 0.0, "2026-01-05T09:10:00+09:00": 1.0,
                     "2026-01-05T15:30:00+09:00": 3.0}
    # Sparse past / stale end (D537): "-" rather than an invented curve.
    assert result_benchmark.load_intraday(tmp_path, "krx", "5m", date(2026, 1, 5), date(2026, 2, 5), identity) is None


def test_us_comp_curve_filters_session_aligns_end_labels_and_requires_attribution(tmp_path):
    identity = resolve_result_benchmark("us", [], None, "5m", "comp")
    rows = [(epoch(ET, 9, 30), 99), (epoch(ET, 9, 35), 100), (epoch(ET, 9, 40), 101),
            (epoch(ET, 16, 0), 102), (epoch(ET, 16, 5), 102), (epoch(ET, 16, 10), 102)]
    write_rows(tmp_path, identity["source"], rows, "provider_intraday")
    curve = result_benchmark.load_intraday(tmp_path, "us", "5m", date(2026, 1, 5), date(2026, 1, 5), identity)
    assert curve == {"2026-01-05T09:30:00-05:00": 0.0, "2026-01-05T09:35:00-05:00": 1.0,
                     "2026-01-05T15:55:00-05:00": 2.0}
    id_1m = resolve_result_benchmark("us", [], None, "1m", "comp")
    write_rows(tmp_path, id_1m["source"], [
        (epoch(ET, 9, 30), 99), (epoch(ET, 9, 31), 100), (epoch(ET, 16, 0), 102), (epoch(ET, 16, 1), 102),
    ], "provider_intraday")
    assert result_benchmark.load_intraday(tmp_path, "us", "1m", date(2026, 1, 5), date(2026, 1, 5), id_1m) == {
        "2026-01-05T09:30:00-05:00": 0.0, "2026-01-05T15:59:00-05:00": 2.0,
    }
    write_rows(tmp_path, identity["source"], rows)  # unattributed
    with pytest.raises(ValueError, match="unattributed"):
        result_benchmark.load_intraday(tmp_path, "us", "5m", date(2026, 1, 5), date(2026, 1, 5), identity)


def test_kr_session_window_matches_the_contract():
    import json
    from pathlib import Path
    contract = Path(__file__).resolve().parents[2] / "contracts/domestic-session-contract.json"
    boundaries = json.loads(contract.read_text())["boundaries"]
    assert (result_benchmark.KR_OPEN_SECS, result_benchmark.KR_CLOSE_SECS) == (
        boundaries["krx_regular_open"], boundaries["krx_session_close"])


# Same series is asserted in Rust `metrics::tests::benchmark_statistics_minute_parity`.
PARITY_EQUITY = {f"2026-01-05T09:{m:02d}:00+09:00": v for m, v in
                 zip((5, 10, 15, 20, 25), (100.0, 101.0, 100.5, 102.0, 103.0))}
PARITY_BENCH = {f"2026-01-05T09:{m:02d}:00+09:00": v for m, v in
                zip((5, 10, 15, 20, 25), (0.0, 0.5, 0.2, 1.1, 1.0))}


def test_benchmark_metrics_parity_values():
    out = shared_metrics.compute_benchmark_metrics(PARITY_EQUITY, PARITY_BENCH, 100.0, "5m")
    assert out == PARITY_EXPECTED


def test_benchmark_metrics_need_overlap():
    assert shared_metrics.compute_benchmark_metrics(PARITY_EQUITY, None, 100.0, "5m") is None
    assert shared_metrics.compute_benchmark_metrics(
        PARITY_EQUITY, {"2026-01-05T09:05:00+09:00": 0.0, "2026-01-05T09:10:00+09:00": 1.0}, 100.0, "5m") is None
    assert shared_metrics.compute_benchmark_metrics(
        PARITY_EQUITY, {"2026-01-06": 0.0, "2026-01-07": 1.0}, 100.0, "5m") is None


PARITY_EXPECTED = {
    "greeks": {"alpha": 84.0576, "beta": 1.2663},
    "benchmark": {"information_ratio": 152.1699, "tracking_error": 63.8461, "treynor_ratio": 115.5584},
}


def test_kr_wide_frames_follow_equity_end_labels():
    kst = lambda h, m: epoch(KST, h, m)
    for frame, secs, rows, expected in [
        ("60m", 3600, [kst(9, 0), kst(15, 0)], [kst(10, 0), kst(16, 0)]),
        ("240m", 14400, [kst(9, 0), kst(13, 0)], [kst(13, 0), kst(17, 0)]),
    ]:
        aligned = result_benchmark.align_to_equity_bars("krx", secs, [(t, 100.0) for t in rows])
        assert [t for t, _ in aligned] == expected, frame


def test_d546_early_close_and_kr_special_session_match_rust_index_minute_session(tmp_path):
    import json
    ledger = tmp_path / "shared/market-calendar/market-ledger.json"
    ledger.parent.mkdir(parents=True, exist_ok=True)
    ledger.write_text(json.dumps({
        "schema_version": 2,
        "entries": [
            {
                "market": "us", "venue": "regular", "date": "20261127",
                "state": "confirmed_open", "basis": "confirmed",
                "boundary_overrides": {
                    "windows": [{"window_code": "regular", "start": "09:30:00", "end": "13:00:00"}]
                },
            },
            {
                "market": "us", "venue": "regular", "date": "20251128",
                "state": "confirmed_open", "basis": "confirmed",
                "holiday_observation": {"kind": "early_close", "regular_close_local": "13:00"},
            },
            {
                "market": "kr", "venue": "krx", "date": "20261119",
                "state": "confirmed_open", "basis": "confirmed",
                "boundary_overrides": {
                    "windows": [{"window_code": "regular", "start": "10:00:00", "end": "16:30:00"}]
                },
            },
        ],
    }), encoding="utf-8")

    et_day = lambda y, mo, d, h, m: int(datetime(y, mo, d, h, m, tzinfo=ET).timestamp())
    # 5m early close: drops 13:05+ flat rows
    id_5m = resolve_result_benchmark("us", [], None, "5m", "comp")
    write_rows(tmp_path, id_5m["source"], [
        (et_day(2026, 11, 27, 12, 55), 100), (et_day(2026, 11, 27, 13, 0), 102),
        (et_day(2026, 11, 27, 13, 5), 101), (et_day(2026, 11, 27, 14, 0), 101),
    ], "provider_intraday")
    assert result_benchmark.load_intraday(tmp_path, "us", "5m", date(2026, 11, 27), date(2026, 11, 27), id_5m) == {
        "2026-11-27T12:50:00-05:00": 0.0,
        "2026-11-27T12:55:00-05:00": 2.0,
    }
    # 120m early close: keeps 14:00 (overlaps 12:00..13:00), drops 16:00 pure flat
    id_120m = resolve_result_benchmark("us", [], None, "120m", "comp")
    write_rows(tmp_path, id_120m["source"], [
        (et_day(2026, 11, 27, 12, 0), 100), (et_day(2026, 11, 27, 14, 0), 103),
        (et_day(2026, 11, 27, 16, 0), 103),
    ], "provider_intraday")
    assert result_benchmark.load_intraday(tmp_path, "us", "120m", date(2026, 11, 27), date(2026, 11, 27), id_120m) == {
        "2026-11-27T10:00:00-05:00": 0.0,
        "2026-11-27T12:00:00-05:00": 3.0,
    }
    # holiday_observation fallback (2025-11-28)
    windows_us = result_benchmark.regular_session_window_map(tmp_path, "us")
    assert windows_us[date(2025, 11, 28)] == (9 * 3600 + 1800, 13 * 3600)
    # KR delayed special day (10:00..16:30 KST): 09:00 and 16:31 dropped, 16:30 closing bar kept at 16:30
    kst_day = lambda h, m: int(datetime(2026, 11, 19, h, m, tzinfo=KST).timestamp())
    id_kr = resolve_result_benchmark("krx", [], None, "5m")
    write_rows(tmp_path, id_kr["source"], [
        (kst_day(9, 0), 99), (kst_day(10, 0), 100), (kst_day(16, 25), 101),
        (kst_day(16, 30), 104), (kst_day(16, 31), 104),
    ])
    assert result_benchmark.load_intraday(tmp_path, "krx", "5m", date(2026, 11, 19), date(2026, 11, 19), id_kr) == {
        "2026-11-19T10:05:00+09:00": 0.0,
        "2026-11-19T16:30:00+09:00": 4.0,
    }
