from __future__ import annotations

import json
from datetime import timedelta
from pathlib import Path
from typing import Any

from lean_backend.historical_store import CandleStoreRangeError
from lean_backend.jobs import JobStore
from lean_backend.service import LeanBacktestService


class GatewayFixtureCandleStore:
    """Adapts old offline gateway fixtures to the new store-provider surface."""

    def __init__(self, gateway: Any) -> None:
        self.gateway = gateway

    def has_equity_period(self, *_args):
        return False

    async def equity_minute_labels(self, market, day):
        # Retained, deliberately small synthetic regular session for these fixtures.
        from datetime import datetime
        from zoneinfo import ZoneInfo
        zone = ZoneInfo('America/New_York' if market == 'us' else 'Asia/Seoul')
        base = datetime.combine(day, datetime.min.time(), zone).replace(hour=9)
        return {int((base + timedelta(minutes=n)).timestamp()) for n in range(6)}

    async def fetch_equity(self, **kwargs: Any) -> list[Any]:
        market = kwargs["market"]
        symbol = kwargs["symbol"]
        start_date = kwargs["start_date"]
        end_date = kwargs["end_date"]
        timeframe = kwargs["timeframe"]
        if market == "us":
            return await self.gateway.fetch_us_daily(symbol, start_date, end_date, "prod")
        if timeframe == "D":
            return await self.gateway.fetch_domestic_daily(symbol, start_date, end_date, "prod")
        bars: list[Any] = []
        current = start_date
        while current <= end_date:
            result = await self.gateway.fetch_domestic_intraday_day(symbol, current, "prod")
            bars.extend(result.bars)
            current += timedelta(days=1)
        return bars

    async def fetch_index(self, **kwargs: Any) -> list[Any]:
        # These old gateway fixtures only contain a domestic index. A US
        # request must remain unavailable rather than reusing that KR seed.
        if kwargs["market"] == "us":
            raise CandleStoreRangeError(
                asset="index_us", market="us", symbol=kwargs["symbol"],
                timeframe=kwargs["timeframe"], start_date=kwargs["start_date"],
                end_date=kwargs["end_date"],
            )
        symbol = {"kospi": "0001", "kosdaq": "1001", "kospi200": "2001"}.get(
            str(kwargs["symbol"]).lower(), kwargs["symbol"]
        )
        try:
            return await self.gateway.fetch_domestic_index_daily(
                symbol, kwargs["start_date"], kwargs["end_date"], "prod"
            )
        except RuntimeError as exc:
            raise CandleStoreRangeError(
                asset="index_kr",
                market="krx",
                symbol=str(symbol),
                timeframe=str(kwargs["timeframe"]),
                start_date=kwargs["start_date"],
                end_date=kwargs["end_date"],
            ) from exc


def build_test_service(
    tmp_path: Path,
    *,
    gateway: Any,
    timeout_seconds: int | None = None,
    image_pull_timeout_seconds: int | None = None,
    max_concurrent_runs: int | None = None,
    candle_store: Any | None = None,
) -> LeanBacktestService:
    kwargs: dict[str, Any] = {
        "gateway": gateway,
        "jobs": JobStore(),
        "workspace_root": tmp_path / "workspace",
        "data_root": tmp_path / "data",
        "candle_store": candle_store or GatewayFixtureCandleStore(gateway),
    }
    if timeout_seconds is not None:
        kwargs["timeout_seconds"] = timeout_seconds
    if image_pull_timeout_seconds is not None:
        kwargs["image_pull_timeout_seconds"] = image_pull_timeout_seconds
    if max_concurrent_runs is not None:
        kwargs["max_concurrent_runs"] = max_concurrent_runs
    # Synthetic fixtures explicitly provide instrument metadata for KRW tick sizing.
    catalog = tmp_path / "data/shared/catalog/kr/symbols.json"
    if not catalog.exists():
        catalog.parent.mkdir(parents=True, exist_ok=True)
        catalog.write_text(json.dumps([{"code": code, "market": "KOSPI", "etf_gubun": "0", "security_group": "ST"}
                                      for code in ("005930", "000660")]))
    # BADROW requires an explicit migrated snapshot, even for an empty offline
    # universe. Production absence must remain a retryable failure.
    badrows = tmp_path / "data/shared/provider-bad-rows/state.json"
    if not badrows.exists():
        badrows.parent.mkdir(parents=True, exist_ok=True)
        badrows.write_text(json.dumps(dict(schema_version=2, revision=1, approval_revision=1,
            seed_migration=dict(version=1, seed_sha256="1"*64, count=0), items={}, events=[], recheck_progress=None)))
    service = LeanBacktestService(**kwargs)

    # Full backtest fixtures exercise data prep/codegen/result assembly, not
    # support-file transport. Leaving a fresh temporary cache here makes the
    # product path download Lean support files and KIS masters during unit
    # tests. Network fallback was rejected: dedicated support layout/parsing
    # tests own that contract, while this shared builder must stay offline.
    async def prepare_support_files_offline(_workspace: Any) -> None:
        return None

    service._prepare_support_files = prepare_support_files_offline
    return service
