"""Canonical synthetic CSV and expected prefix shared with the Rust Native test."""
import json
from datetime import UTC, date, datetime
from hashlib import sha256
from pathlib import Path

import httpx
import pytest
from lean_backend.historical_store import HistoricalCandleStore
from lean_backend.preroll import (
    Preparation,
    current,
    market_clock,
    strategy_requirements,
)
from lean_service_service_builder_support import build_test_service

CASES = json.loads(Path(__file__).with_name("fixtures").joinpath("preroll_inputs.json").read_text())
STRATEGY = """
version: "1.2"
metadata: {name: Physical preroll}
strategy:
  id: physical_preroll
  indicators:
    - {id: sma, alias: trend, params: {period: 3}}
  entry:
    conditions:
      - {indicator: trend, operator: greater_than, value: 0}
"""


@pytest.mark.asyncio
@pytest.mark.parametrize("case", CASES, ids=lambda case: f"{case['market']}-{case['timeframe']}")
async def test_lean_uses_identical_physical_prefix_and_end_bound(tmp_path, case):
    market, timeframe = case["market"], case["timeframe"]
    symbol, session, folder = ("AAPL", "regular", "usa") if market == "us" else ("005930", "J", "krx")
    period = {"1d": "D", "1w": "W", "1mo": "M", "1y": "Y", "1m": "1m", "15m": "1m"}[timeframe]
    daily = period in {"D", "W", "M", "Y"}
    if market == "us" and not daily:
        period = timeframe
    root = tmp_path / "data"
    path = root / "candle-store" / market / period / f"{symbol}.csv"
    path.parent.mkdir(parents=True)
    path.write_text("".join(f"{stamp},{price},{price},{price},{price},10\n"
                            for price, stamp in enumerate(case["labels"], start=100)))

    def reject_network(request):
        raise AssertionError(f"unexpected network request: {request.url}")

    store = HistoricalCandleStore(root, "http://unused", transport=httpx.MockTransport(reject_network))
    service = build_test_service(tmp_path, gateway=object(), candle_store=store)
    workspace = service._prepare_workspace("preroll")
    start, end = date.fromisoformat(case["start"]), date.fromisoformat(case["end"])
    plan = strategy_requirements(STRATEGY, {}, timeframe, "us" if market == "us" else "kr")
    prep = Preparation(plan, start, end, market, timeframe, session, datetime(2026, 1, 1, tzinfo=UTC))
    token = current.set(prep)
    try:
        args = dict(workspace=workspace, symbols=[symbol], start_date=start, end_date=end,
                    interval=timeframe, mode="prod", signal_start=start)
        if market == "us":
            await service._prepare_us_data(**args)
        else:
            await service._prepare_krx_data(job_id="preroll", **args)
    finally:
        current.reset(token)

    generated = workspace.data_dir / "equity" / folder / ("daily" if daily else "minute") / f"{symbol.lower()}.csv"
    clock = market_clock(market, timeframe)
    fmt = "%Y%m%d %H:%M:%S" if daily else "%Y%m%d %H:%M"
    times = [int(datetime.strptime(line.split(",")[0], fmt).replace(tzinfo=clock).timestamp())
             for line in generated.read_text().splitlines()]
    assert times == case["available"]
    diag, = prep.diagnostics
    for key in ("required_bars", "acquired_preroll_bars", "shortfall_bars", "affected_bars", "excluded_after_end_bars"):
        assert diag[key] == case[key]
    digest = sha256(",".join(map(str, times[:diag["acquired_preroll_bars"]])).encode()).hexdigest()
    assert digest == case["prefix_sha256"]
    assert prep.data_start == datetime.fromtimestamp(times[0], clock).date()
    print(f"LEAN {market} {timeframe}: prefix {digest} diagnostic {json.dumps(diag, ensure_ascii=False)}")
