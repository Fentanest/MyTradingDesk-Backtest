"""Offline canonical-store -> projection -> codegen -> result coverage."""
import hashlib
import json
from datetime import UTC, date, datetime, timedelta

import httpx
import pytest

from kis_backtest.benchmark import RESULT_BENCHMARKS
from lean_backend.historical_store import HistoricalCandleStore
from lean_service_backtest_completion_support import patch_successful_backtest
from lean_service_backtest_harness_support import build_backtest_service
from lean_service_domestic_request_support import build_domestic_daily_request
from lean_service_us_request_support import build_us_daily_request


def seed_index(service, market, *, attributed=True):
    path = service.data_root / RESULT_BENCHMARKS[market]["source"]
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = []
    for day, close in [("2023-01-01", 90), ("2024-05-01", 100), ("2024-05-02", 110)]:
        stamp = int(datetime.fromisoformat(day).replace(tzinfo=UTC).timestamp())
        line = f"{stamp},{close},{close},{close},{close},0"
        if attributed:
            line += ",ls,provider_official"
            proof = "1" * 64
            content = hashlib.sha256(line.encode()).hexdigest()
            line += f",{proof}," + hashlib.sha256((content + proof).encode()).hexdigest()
        lines.append(line)
    path.write_text("\n".join(lines) + "\n")
    return path


@pytest.mark.parametrize("market", ["krx", "us"])
@pytest.mark.parametrize("available", [True, False])
async def test_result_benchmark_full_flow(monkeypatch, tmp_path, market, available, record_property):
    service = build_backtest_service(tmp_path)
    seed = seed_index(service, market)
    if not available:
        seed.unlink()
        seed_index(service, "krx" if market == "us" else "us")
    canonical = HistoricalCandleStore(service.data_root, "http://offline.invalid",
        transport=httpx.MockTransport(lambda _: httpx.Response(404)))
    # Keep the existing synthetic equity fixture, but use the real index reader.
    service.candle_store.fetch_index = canonical.fetch_index
    request = (build_us_daily_request() if market == "us" else build_domestic_daily_request())
    request = request.model_copy(update={"end_date": "2024-05-02"})
    patch_successful_backtest(service, monkeypatch)

    result = await service._perform_backtest("benchmark-offline", request)
    workspace = service._prepare_workspace("benchmark-offline")
    code = (workspace.project_dir / "main.py").read_text()
    compile(code, "main.py", "exec")
    record_property("synthetic_result", json.dumps(dict(
        market=market, available=available, curve=result["benchmark_curve"],
        identity=result["benchmark"], code_sha256=hashlib.sha256(code.encode()).hexdigest())))
    if available:
        assert result["benchmark_curve"] == {"2024-05-01": 0.0, "2024-05-02": 10.0}
        assert result["benchmark"] == RESULT_BENCHMARKS[market]
        assert f'/Data/index/{market}/daily/' in code
        assert f'"{RESULT_BENCHMARKS[market]["id"]}"' in code
        assert "self.SetBenchmark(result_benchmark)" in code
    else:
        assert result["benchmark_curve"] is None
        assert result["benchmark"] is None
        assert "self.SetBenchmark(lambda _dt: 0)" in code
        assert "class ResultBenchmarkData" not in code


@pytest.mark.parametrize("market", ["krx", "us"])
@pytest.mark.parametrize("lag_days", [14, 15])
async def test_result_benchmark_latest_date_guard(monkeypatch, tmp_path, market, lag_days):
    service = build_backtest_service(tmp_path)
    path = seed_index(service, market)
    # A newer row outside the request must not hide a stale in-range tail.
    stamp = int(datetime(2024, 6, 1, tzinfo=UTC).timestamp())
    line = f"{stamp},120,120,120,120,0,ls,provider_official"
    content = hashlib.sha256(line.encode()).hexdigest()
    proof = "1" * 64
    with path.open("a") as stream:
        stream.write(f"{line},{proof}," + hashlib.sha256((content + proof).encode()).hexdigest() + "\n")
    service.candle_store.fetch_index = HistoricalCandleStore(
        service.data_root, "http://offline.invalid",
        transport=httpx.MockTransport(lambda _: pytest.fail("benchmark test must stay offline")),
    ).fetch_index
    request = build_us_daily_request() if market == "us" else build_domestic_daily_request()
    end_date = date(2024, 5, 2) + timedelta(days=lag_days)
    request = request.model_copy(update={"end_date": end_date.isoformat()})
    job_id = "benchmark-latest-date"
    await service.jobs.create(
        job_id=job_id, strategy_name="sma", symbols=request.symbols,
        start_date=request.start_date, end_date=request.end_date, interval=request.interval,
    )
    patch_successful_backtest(service, monkeypatch)

    result = await service._perform_backtest(job_id, request)
    workspace = service._prepare_workspace(job_id)
    code = (workspace.project_dir / "main.py").read_text()
    csv_path = workspace.data_dir / "index" / market / "daily" / f'{RESULT_BENCHMARKS[market]["id"]}.csv'
    status = await service.jobs.get(job_id)
    reason = "비교 지수의 마지막 날짜가 백테스트 종료일보다 14일 넘게 오래되어 시장 대비 성과를 계산하지 않았습니다."
    if lag_days == 14:
        assert result["benchmark_curve"] == {"2024-05-01": 0.0, "2024-05-02": 10.0}
        assert result["benchmark"] == RESULT_BENCHMARKS[market]
        assert "self.SetBenchmark(result_benchmark)" in code
        assert reason not in status.logs
    else:
        assert result["benchmark_curve"] is None
        assert result["benchmark"] is None
        assert "self.SetBenchmark(lambda _dt: 0)" in code
        assert not csv_path.exists()
        assert reason in status.logs
    # Independently cover result assembly from a pre-existing projection.
    projected = workspace.data_dir / "guard-test.csv"
    projected.write_text("20240501,100,100,100,100,0\n20240502,110,110,110,110,0\n")
    assert service._load_benchmark_curve(
        projected, request.start_date, request.end_date,
    ) == result["benchmark_curve"]


@pytest.mark.parametrize("damage", ["legacy", "hash", "recovery"])
async def test_us_benchmark_rejects_unverified_source(tmp_path, damage):
    service = build_backtest_service(tmp_path)
    path = seed_index(service, "us", attributed=damage != "legacy")
    if damage == "hash":
        path.write_text(path.read_text().replace(",110,110,110,110,0,", ",120,120,120,120,0,"))
    if damage == "recovery":
        path.with_suffix(".csv.recovery-conflict").touch()
    service.candle_store.fetch_index = HistoricalCandleStore(
        service.data_root, "http://offline.invalid").fetch_index
    workspace = service._prepare_workspace("unverified")
    symbol = await service._prepare_result_benchmark_data(
        "unverified", workspace, "us", "1d", date(2024, 5, 1), date(2024, 5, 2))
    projected = workspace.data_dir / "index/us/daily/spx.csv"
    if damage == "recovery":
        # Marker-only is explicitly permitted; actual seal damage above is not.
        assert symbol == "spx"
        assert service._load_benchmark_curve(projected, "2024-05-01", "2024-05-02") == {
            "2024-05-01": 0.0, "2024-05-02": 10.0,
        }
    else:
        assert symbol is None
        assert not projected.exists()


@pytest.mark.parametrize("market", ["krx", "us"])
async def test_intraday_benchmark_is_disabled_with_common_guidance(tmp_path, market):
    service = build_backtest_service(tmp_path)
    async def forbidden(**kwargs):
        pytest.fail("intraday performance must not read daily benchmark")
    service.candle_store.fetch_index = forbidden
    await service.jobs.create(job_id="intraday", strategy_name="fixture", symbols=[],
        start_date="2024-05-01", end_date="2024-05-02", interval="15m")
    symbol = await service._prepare_result_benchmark_data(
        "intraday", service._prepare_workspace("intraday"), market, "15m",
        date(2024, 5, 1), date(2024, 5, 2))
    assert symbol is None
    status = await service.jobs.get("intraday")
    assert "분봉 백테스트에는 비교 지수를 제공하지 않습니다." in status.logs


@pytest.mark.parametrize("market", ["krx", "us"])
async def test_period_comparison_keeps_canonical_daily_prices(tmp_path, market):
    service = build_backtest_service(tmp_path)
    seed_index(service, market)
    service.candle_store.fetch_index = HistoricalCandleStore(
        service.data_root, "http://offline.invalid").fetch_index
    workspace = service._prepare_workspace("weekly")
    symbol = await service._prepare_result_benchmark_data(
        "weekly", workspace, market, "1w", date(2024, 5, 1), date(2024, 5, 2))
    assert symbol == RESULT_BENCHMARKS[market]["id"]
    assert service._load_benchmark_curve(
        workspace.data_dir / "index" / market / "daily" / f"{symbol}.csv",
        "2024-05-01", "2024-05-02") == {"2024-05-01": 0.0, "2024-05-02": 10.0}
