"""LEAN 실행 오케스트레이션과 Track D/P4b 저장 경로 계약.

지수 정본은 ``DATA_ROOT/candle-store/index`` exact overlay에서만 읽는다.
종전 ``DATA_ROOT/index`` fallback은 호스트 ``data/candle-store/index``와 분리된
컨테이너 전용 사본을 만들 수 있어 기각한다.

P4b 결론: 주식·지수의 확정 과거는 ``HistoricalCandleStore``만 읽는다.
Postgres/context cache, LEAN 전용 파일 캐시, gateway broker chart를 순차 폴백하던
경로는 부분 범위를 정상 데이터로 위장하고 single-writer를 깨므로 기각했다.

P4c 결론: E4-DISP 전수 처분을 통과해 남아 있던 ``ContextCacheClient`` 생성자
호환성도 제거했다. 다시 폴백을 연결하면 단일 리더 계약을 깨므로 기각한다.
N7-D: Read both legacy six-column and v2 ten-column rows. Restrict numeric
parsing to OHLCV so provenance columns cannot hide valid history.
"""

from __future__ import annotations

import asyncio
import json
import logging
import math
import os
import shutil
import time
import zipfile
from dataclasses import dataclass
from datetime import UTC, date, datetime, timedelta
from io import BytesIO
from pathlib import Path
from typing import Any
from uuid import uuid4
from zoneinfo import ZoneInfo

import httpx
import pandas as pd
import yaml
from kis_backtest.benchmark import RESULT_BENCHMARKS, resolve_result_benchmark
from kis_backtest.codegen.generator import (
    CodeGenConfig,
    LeanCodeGenerator,
    resolve_runtime_benchmark_targets,
)
from kis_backtest.file.loader import StrategyFileLoader, StrategyYamlLoader
from kis_backtest.lean.executor import LeanExecutor, LeanRun, lean_container_name
from kis_backtest.lean.project_manager import LeanProject
from kis_backtest.lean.result_formatter import parse_lean_value
from kis_backtest.models.market_data import Bar, IndexBar
from pydantic import ValidationError

from . import shared_metrics
from .costs import CostResolutionError, ResolvedCosts, load_cost_table, resolve_costs
from .equity_data import INPUTS as EQUITY_INPUTS
from .equity_data import project_minutes, project_periods
from .gateway_client import GatewayClient
from .historical_store import (
    CandleStoreError,
    CandleStoreRangeError,
    HistoricalCandleStore,
    label_in_requested_window,
)
from .historical_support import validate_historical_sources, validate_session_source
from .http_errors import reason_code, user_error, with_code
from .jobs import JobStore
from .schemas import BacktestRunRequest
from .strategy_support import (
    collect_lean_unsupported_strategy_features,
    validate_lean_document,
)
from .us_identity import collect_identity_warnings

logger = logging.getLogger(__name__)

LEAN_RAW_BASE = "https://raw.githubusercontent.com/QuantConnect/Lean/master/Data"
KIS_MASTER_URLS = {
    "kospi": "https://new.real.download.dws.co.kr/common/master/kospi_code.mst.zip",
    "kosdaq": "https://new.real.download.dws.co.kr/common/master/kosdaq_code.mst.zip",
}


class LeanBacktestError(RuntimeError):
    """Raised when the Lean backtest flow fails in a user-facing way.

    ``path`` picks the generic guidance for an uncoded reason (http_errors.user_error).
    """

    def __init__(self, reason: str, path: str = "preflight") -> None:
        super().__init__(reason)
        self.path = path


def strategy_error(exc: Exception) -> LeanBacktestError:
    """Wrap a strategy-document failure without hiding its refusal code.

    pydantic puts the validator's ``CODE: path`` after a header line, so the
    first error message is used as the reason. YAML syntax and structural
    errors are an unreadable strategy file, as in Rust's YAML parser.
    """
    if isinstance(exc, ValidationError):
        first = str(exc.errors()[0].get("msg", "")).removeprefix("Value error, ")
        if reason_code(first)[0]:
            return LeanBacktestError(first)
        return LeanBacktestError(str(exc), path="strategy_read")
    if isinstance(exc, yaml.YAMLError):
        return LeanBacktestError(str(exc), path="strategy_read")
    return LeanBacktestError(str(exc))


def candle_store_guidance(exc: CandleStoreError, symbol: str, kind: str) -> str:
    logger.warning("Historical candle read failed: %s", exc, exc_info=True)
    message = f"{symbol}: {kind}을 불러오지 못했습니다. "
    if isinstance(exc, CandleStoreRangeError):
        if exc.not_collected:
            if exc.not_collected == "수집 대상 확인 불가":
                return message + "수집 대상 상태를 확인할 수 없습니다. 수집 대상에서 목록을 다시 확인하고, 계속 실패하면 운영자 런북에 따라 수집 서비스, 종목 마스터 읽기 상태와 저장 경로 권한을 점검해 주세요."
            if exc.not_collected == "휴지통":
                return message + "수집 대상의 휴지통에서 종목을 복원한 뒤 수집을 실행해 주세요."
            return message + "수집 대상에서 종목 상태를 확인하고 수집 대상으로 등록해 주세요."
        if exc.request_id:
            if exc.ingestion_state == "failed":
                if exc.ingestion_error_class == "basis_mismatch":
                    return message + "기존 보충 수집이 저장 데이터와 공급자 데이터의 가격 기준 차이로 중단됐습니다. 운영자의 데이터 점검·재적재가 필요합니다. 백테스트를 다시 실행해도 자동으로 재수집되지 않습니다."
                return message + "기존 보충 수집이 실패했습니다. 캔들 관리에서 실패 사유와 재시도 가능 여부를 확인해 주세요. 백테스트를 다시 실행해도 자동으로 재수집되지 않습니다."
            if exc.ingestion_state in {"new", "queued"}:
                return message + "보충 수집 요청이 대기 중입니다. 캔들 관리에서 완료 여부를 확인한 뒤 다시 실행해 주세요."
            if exc.ingestion_state == "running":
                return message + "보충 수집이 진행 중입니다. 캔들 관리에서 완료 여부를 확인한 뒤 다시 실행해 주세요."
            if exc.ingestion_state in {"paused", "pausing"}:
                return message + "보충 수집이 일시정지 상태입니다. 캔들 관리에서 요청 상태를 확인해 주세요."
            if exc.ingestion_state == "completed":
                return message + "기존 보충 수집은 완료 상태입니다. 잠시 뒤 다시 실행해도 요청 기간의 저장 데이터가 부족하면 운영자의 데이터 점검이 필요합니다."
            return message + "보충 수집 요청은 등록됐지만 현재 처리 상태를 확인하지 못했습니다. 캔들 관리에서 요청 상태를 확인해 주세요."
    return message + "캔들 관리에서 종목과 기간을 확인한 뒤 수집을 실행해 주세요."

def validate_lean_market_context(request: BacktestRunRequest) -> None:
    """Select a verified CSV execution capability; never relabel another axis."""
    if request.parameter_grid or request.walk_forward is not None or request.optimization_objective is not None:
        raise LeanBacktestError(
            "LEAN_MARKET_CONTEXT_UNSUPPORTED: "
            "request.parameter_grid/walk_forward/optimization_objective; "
            "실행 방식에서 캔들 재생을 선택해 주세요."
        )
    if request.dynamic_universe is not None:
        raise LeanBacktestError(
            "LEAN_MARKET_CONTEXT_UNSUPPORTED: "
            "request.dynamic_universe; "
            "동적 유니버스는 LEAN 에서 지원하지 않습니다. 실행 방식에서 캔들 재생을 선택해 주세요."
        )
    fill_model = (request.fill_model or "").strip()
    if fill_model not in {"", "candle_close"}:
        raise LeanBacktestError(
            "LEAN_FILL_MODEL_UNSUPPORTED: "
            f"request.fill_model={fill_model}; "
            "LEAN 은 캔들 종가 체결만 지원합니다. 실행 방식에서 캔들 재생을 선택해 주세요."
        )
    if request.portfolio_allocation == "shared_cash":
        from kis_backtest.core.risk_policy import portfolio_risk_refusal

        raise LeanBacktestError(portfolio_risk_refusal("request.portfolio_allocation=shared_cash"))
    if request.portfolio_allocation != "equal_static":
        raise LeanBacktestError(
            "LEAN_MARKET_CONTEXT_UNSUPPORTED: "
            f"request.portfolio_allocation={request.portfolio_allocation}; "
            "실행 방식에서 캔들 재생을 선택해 주세요."
        )
    path = Path(__file__).with_name("backtest_engine_capabilities.json")
    table = json.loads(path.read_text())
    profile = table["lean"].get(request.market, {}) if table.get("schema_version") == 1 else {}
    sessions = profile.get("minute_order_windows" if request.uses_chronological_minutes else "sessions", [])
    if (detect_market(request.symbols) != profile.get("data_market")
            or request.session not in sessions
            or request.venue not in profile.get("venues", [])
            or request.interval not in profile.get("intervals", [])):
        raise LeanBacktestError(
            "LEAN_MARKET_CONTEXT_UNSUPPORTED: "
            f"request.market={request.market}, venue={request.venue}, session={request.session}, interval={request.interval}; "
            "실행 방식에서 캔들 재생을 선택해 주세요."
        )


@dataclass(frozen=True)
class JobWorkspace:
    root: Path
    data_dir: Path
    project_dir: Path
    output_dir: Path


def resolve_lean_costs(
    request: BacktestRunRequest, instruments: dict[str, dict[str, str]],
    us_catalog: dict[str, dict[str, str]] | None = None,
) -> ResolvedCosts:
    """Both execution capabilities use the same cost resolver."""
    validate_lean_market_context(request)
    try:
        return resolve_costs(
            load_cost_table(),
            market=request.market,
            us_catalog=us_catalog,
            broker=request.broker,
            venue=request.venue,
            instruments=instruments,
            symbols=request.symbols,
            start_date=request.start_date,
            end_date=request.end_date,
            commission_rate=request.commission_rate,
            tax_rate=request.tax_rate,
            slippage=request.slippage,
        )
    except CostResolutionError as exc:
        raise LeanBacktestError(str(exc)) from exc


def load_us_cost_catalog(data_root: Path) -> dict[str, dict[str, str]]:
    try:
        rows = json.loads((data_root / "shared/catalog/us/symbols.json").read_text())
        return {row["symbol"]: row for row in rows}
    except (OSError, ValueError, KeyError, TypeError):
        return {}


def detect_market(symbols: list[str]) -> str:
    normalized = [symbol.strip().upper() for symbol in symbols if symbol.strip()]
    if normalized and all(
        symbol.isdigit() and len(symbol) == 6 for symbol in normalized
    ):
        return "krx"
    if normalized and all(
        symbol.isascii()
        and not (symbol.isdigit() and len(symbol) == 6)
        and symbol.replace(".", "").replace("-", "").isalnum()
        for symbol in normalized
    ):
        return "us"
    raise LeanBacktestError(
        "국내 종목과 미국 종목이 섞인 혼합 시장은 함께 백테스트할 수 없습니다. 같은 시장 종목만 선택해 주세요."
    )


def build_backtest_assumptions(
    request: BacktestRunRequest, market: str, costs: ResolvedCosts
) -> dict[str, Any]:
    """Cross-engine result contract for the market data actually executed."""
    return {
        "symbols": request.symbols,
        "start_date": request.start_date,
        "end_date": request.end_date,
        "interval": request.interval,
        "market": "us" if market == "us" else "kr",
        "session": (request.order_window or "regular") if market == "us" else "J",
        **({
            "input_minute_mode": ("chronological_with_daytime" if request.order_window == "daytime"
                                  else "chronological_pre_reg_after"),
            "input_contract_version": 2,
            "order_window": request.order_window,
        } if request.uses_chronological_minutes else {}),
        "venue": "us" if market == "us" else "krx",
        "initial_capital": request.initial_capital,
        # Rust `BacktestAssumptions` 와 같은 비용 필드. commission_rate·tax_rate 는
        # 사용자 입력(없으면 None), 적용값은 commission_rates·sell_tax_schedule.
        "broker": costs.broker,
        "commission_rate": costs.commission_input,
        "commission_rates": costs.commission_rates,
        "tax_rate": costs.tax_rate_input,
        "sell_tax_schedule": costs.sell_tax_schedule,
        "us_sell_fees": costs.us_sell_fees,
        "slippage": costs.slippage,
        "fee_schedule": costs.fee_schedule,
        "max_volume_participation_pct": None,
        "fill_model": "quantconnect_lean",
        "portfolio_allocation": "single_series",
        "rebalance_every_bars": None,
        "membership_mode": "off",
    }


from kis_backtest.codegen.krx_ticks import load_krx_instruments


def load_krx_symbol_markets(data_root: Path, symbols: list[str]) -> dict[str, str]:
    """beta/alpha auto 해석용 KOSPI/KOSDAQ 원장. 없으면 추측하지 않는다."""
    path = data_root / "shared" / "catalog" / "kr" / "symbols.json"
    try:
        rows = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        rows = []
    wanted = {symbol.strip().upper() for symbol in symbols}
    return {
        str(row.get("code", "")).strip().upper(): str(row.get("market", ""))
        .strip()
        .upper()
        for row in rows
        if isinstance(row, dict) and str(row.get("code", "")).strip().upper() in wanted
    }


INTRADAY_INTERVAL_MINUTES = {
    "1m": 1,
    "3m": 3,
    "5m": 5,
    "10m": 10,
    "15m": 15,
    "30m": 30,
    "60m": 60,
    "120m": 120,
    "240m": 240,
}


def scan_corporate_event_jumps(bars, symbol: str) -> list[str]:
    """감자·재상장 점프 경고 — Rust `scan_corporate_event_jumps` 와 같은 규칙.

    인접 종가가 0.5x~2.0x 를 벗어나면 정상 가격 변동일 수 없다(상하한가 ±30%).
    실측: 2026년에만 66건 — 원소스와 일치하는 정상 데이터지만, 가격만 보는
    백테스트는 그 점프를 손익으로 오인한다(예: 011330 518→4,640, 9:1 감자를
    +800% 수익으로). 결과를 조작하지 않고 "신뢰 불가"를 명시한다.
    """
    warnings: list[str] = []
    prev = None
    for bar in bars:
        close = float(bar.close)
        if close <= 0:
            prev = None
            continue
        if prev:
            ratio = close / prev
            if ratio < 0.5 or ratio > 2.0:
                day = bar.time.strftime("%Y-%m-%d")
                warnings.append(
                    f"{symbol} {day}: 직전 캔들 대비 종가가 {ratio:.2f}배로 변했습니다. "
                    "이 구간을 포함한 수익률은 신뢰할 수 없습니다. 가격 변동 원인과 데이터를 확인해 주세요."
                )
        prev = close
    return warnings


# 국장 지수 계열 이름 → KIS 지수코드. Rust `domestic_index_code_for_target` ·
# `normalize_series_target` 과 같은 매핑이어야 두 엔진이 같은 지수를 본다.
DOMESTIC_INDEX_CODES = {
    "kospi": "0001",
    "kosdaq": "1001",
    "kospi200": "2001",
}

DAILY_INTERVAL_RULES = {
    "1d": None,
    "1w": "W-FRI",
    "1mo": "ME",
    "1y": "YE",
}


def normalize_interval(interval: str) -> str:
    normalized = interval.strip().lower() or "1d"
    aliases = {
        "minute": "1m",
        "min": "1m",
        "intraday": "1m",
        "daily": "1d",
        "day": "1d",
        "weekly": "1w",
        "week": "1w",
        "monthly": "1mo",
        "month": "1mo",
        "yearly": "1y",
        "year": "1y",
    }
    return aliases.get(normalized, normalized)


def is_daily_interval(interval: str) -> bool:
    return normalize_interval(interval) in DAILY_INTERVAL_RULES


MINUTE_BENCHMARK_WARNING = "분봉 벤치마크 없음: 분봉 지수 데이터가 없어 알파·베타 및 비교 곡선을 산출하지 않습니다."


def _lean_order_epoch(raw: Any) -> float:
    """LEAN 주문 시각(UTC ISO-8601, 무오프셋이면 UTC)의 epoch 초."""
    parsed = datetime.fromisoformat(str(raw).replace("Z", "+00:00"))
    return (parsed if parsed.tzinfo else parsed.replace(tzinfo=UTC)).timestamp()


def market_zone(market: str) -> ZoneInfo:
    return ZoneInfo("America/New_York" if market == "us" else "Asia/Seoul")


def format_market_time_key(value: datetime | int | float, interval: str, market: str) -> str:
    """결과 곡선·거래 시각의 **단일 키 정본**(Rust `candle_time_key_for_market` 와 같은 모양).

    일·주·월·연봉은 `YYYY-MM-DD`, 분봉은 시장 시간대 오프셋이 붙은 ISO-8601
    (`2026-03-04T09:05:00+09:00`, 11월 US 폴백일은 `-04:00`/`-05:00` 으로 갈린다).
    입력은 epoch 초(분봉=시장 시간대로, 일봉 시계는 UTC 날짜가 정본), 시간대 있는
    datetime(시장 시간대로 변환), naive datetime(시장 현지 시각 — `fold` 유지)이다.
    """
    zone = market_zone(market)
    daily = is_daily_interval(interval)
    if isinstance(value, (int, float)):
        dt = datetime.fromtimestamp(value, UTC if daily else zone)
    elif value.tzinfo is None:
        dt = value.replace(tzinfo=zone)
    else:
        dt = value.astimezone(zone)
    return dt.strftime("%Y-%m-%d") if daily else dt.isoformat(timespec="seconds")


def validate_lean_strategy(strategy_yaml: str, param_overrides=None) -> None:
    try:
        unsupported = collect_lean_unsupported_strategy_features(strategy_yaml, param_overrides)
    except (yaml.YAMLError, ValueError) as exc:
        raise strategy_error(exc) from exc
    if unsupported:
        # 첫 사유의 코드가 error_code·안내 문구를 정한다. 두 엔진 모두 거부하는 HISTORICAL_* 를
        # 앞에 둔다(LEAN_* 문구의 「캔들 재생 선택」은 그때 해결책이 아니다).
        unsupported.sort(key=lambda reason: not reason.startswith("HISTORICAL_"))
        raise LeanBacktestError("; ".join(unsupported))


def prepare_lean_strategy(strategy_yaml: str, request: BacktestRunRequest):
    """Shared, side-effect-free acceptance boundary for checks and actual jobs."""
    from kis_backtest.core.risk_policy import (
        apply_request,
        resolve_policy,
        validate_policy,
    )
    from kis_backtest.core.schema import RiskSchema
    from kis_backtest.file.loader import StrategyYamlLoader
    try:
        validate_lean_document(strategy_yaml, request.model_dump(exclude_none=True))
        validate_lean_market_context(request)
        has_session = validate_historical_sources(strategy_yaml, request.param_overrides)
        validate_session_source(request, has_session, detect_market(request.symbols))
        validate_lean_strategy(strategy_yaml, request.param_overrides)
        raw = yaml.load(strategy_yaml, Loader=StrategyYamlLoader) or {}
        fields = request.model_dump(exclude_none=True)
        policy = resolve_policy(raw, fields)
        try:
            validate_policy(policy, request.interval)
        except ValueError as exc:
            raise LeanBacktestError(str(exc)) from exc
        schema = StrategyFileLoader.load_schema_with_params(
            yaml.safe_dump(apply_request(raw, fields), allow_unicode=True), request.param_overrides)
        schema.risk = schema.risk or RiskSchema()
        schema.risk.policy = policy
        # Constructor owns daily-period, indicator, alias/output and series guards.
        LeanCodeGenerator(schema, CodeGenConfig(market=detect_market(request.symbols),
                                               interval=request.interval, session=request.session))
        return schema, has_session
    except (yaml.YAMLError, ValueError) as exc:
        raise strategy_error(exc) from exc


def interval_to_minutes(interval: str) -> int:
    normalized = normalize_interval(interval)
    if normalized in INTRADAY_INTERVAL_MINUTES:
        return INTRADAY_INTERVAL_MINUTES[normalized]
    raise LeanBacktestError("지원하지 않는 분봉 주기입니다. 주기를 다시 선택해 주세요.")


def resample_daily_bars(bars: list[Bar], interval: str) -> list[Bar]:
    normalized = normalize_interval(interval)
    if normalized == "1d":
        return sorted(bars, key=lambda item: item.time)
    if not bars:
        return []
    rule = DAILY_INTERVAL_RULES.get(normalized)
    if not rule:
        raise LeanBacktestError("지원하지 않는 기간봉 주기입니다. 주기를 다시 선택해 주세요.")
    frame = pd.DataFrame(
        [
            {
                "time": bar.time,
                "open": bar.open,
                "high": bar.high,
                "low": bar.low,
                "close": bar.close,
                "volume": bar.volume,
            }
            for bar in bars
        ]
    ).set_index("time")
    resampled = (
        frame.sort_index()
        .resample(rule, label="right", closed="right")
        .agg(
            {
                "open": "first",
                "high": "max",
                "low": "min",
                "close": "last",
                "volume": "sum",
            }
        )
        .dropna(subset=["open", "high", "low", "close"])
    )
    aggregated: list[Bar] = []
    for timestamp, row in resampled.iterrows():
        aggregated.append(
            Bar(
                time=timestamp.to_pydatetime(),
                open=float(row["open"]),
                high=float(row["high"]),
                low=float(row["low"]),
                close=float(row["close"]),
                volume=int(row["volume"]),
            )
        )
    return aggregated


def resample_bars(bars: list[Bar], interval: str) -> list[Bar]:
    normalized = normalize_interval(interval)
    if normalized == "1m":
        return sorted(bars, key=lambda item: item.time)
    if not bars:
        return []
    freq = f"{interval_to_minutes(normalized)}min"
    frame = pd.DataFrame(
        [
            {
                "time": bar.time,
                "open": bar.open,
                "high": bar.high,
                "low": bar.low,
                "close": bar.close,
                "volume": bar.volume,
            }
            for bar in bars
        ]
    ).set_index("time")
    resampled = (
        frame.sort_index()
        .resample(freq, label="right", closed="right")
        .agg(
            {
                "open": "first",
                "high": "max",
                "low": "min",
                "close": "last",
                "volume": "sum",
            }
        )
        .dropna(subset=["open", "high", "low", "close"])
    )
    aggregated: list[Bar] = []
    for timestamp, row in resampled.iterrows():
        aggregated.append(
            Bar(
                time=timestamp.to_pydatetime(),
                open=float(row["open"]),
                high=float(row["high"]),
                low=float(row["low"]),
                close=float(row["close"]),
                volume=int(row["volume"]),
            )
        )
    return aggregated


def write_equity_csv(
    bars: list[Bar],
    destination: Path,
    *,
    daily: bool,
    market: str,
    periodic: bool = False,
) -> None:
    destination.parent.mkdir(parents=True, exist_ok=True)
    lines: list[str] = []
    for bar in sorted(bars, key=lambda item: item.time):
        if daily:
            stamp = bar.time.strftime("%Y%m%d %H:%M:%S" if periodic else "%Y%m%d")
        else:
            stamp = bar.time.strftime("%Y%m%d %H:%M")
        if market == "us" and not daily:
            # Keep direct provider values round-trippable through the LEAN reader.
            lines.append(f"{stamp},{bar.open},{bar.high},{bar.low},{bar.close},{bar.volume}")
            continue
        if market == "krx":
            open_value = int(round(bar.open))
            high_value = int(round(bar.high))
            low_value = int(round(bar.low))
            close_value = int(round(bar.close))
        else:
            open_value = round(float(bar.open), 4)
            high_value = round(float(bar.high), 4)
            low_value = round(float(bar.low), 4)
            close_value = round(float(bar.close), 4)
        lines.append(
            f"{stamp},{open_value},{high_value},{low_value},{close_value},{int(bar.volume)}"
        )
    destination.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")


def write_index_csv(index_bars: list[IndexBar], destination: Path) -> None:
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("w", encoding="utf-8") as handle:
        for bar in sorted(index_bars, key=lambda item: item.time):
            handle.write(bar.to_lean_csv_line() + "\n")


def read_cached_daily_equity(path: Path) -> list[Bar]:
    if not path.exists():
        return []
    bars: list[Bar] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        columns = line.split(",")
        if len(columns) < 6:
            continue
        bars.append(
            Bar(
                time=datetime.strptime(columns[0], "%Y%m%d %H:%M:%S" if " " in columns[0] else "%Y%m%d"),
                open=float(columns[1]),
                high=float(columns[2]),
                low=float(columns[3]),
                close=float(columns[4]),
                volume=int(float(columns[5])),
            )
        )
    return bars


def read_cached_minute_equity(path: Path) -> list[Bar]:
    if not path.exists():
        return []
    bars: list[Bar] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        columns = line.split(",")
        if len(columns) < 6:
            continue
        bars.append(
            Bar(
                time=datetime.strptime(columns[0], "%Y%m%d %H:%M"),
                open=float(columns[1]),
                high=float(columns[2]),
                low=float(columns[3]),
                close=float(columns[4]),
                volume=int(float(columns[5])),
            )
        )
    return bars


def read_cached_daily_index(path: Path) -> list[IndexBar]:
    if not path.exists():
        return []
    bars: list[IndexBar] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        columns = line.split(",")
        if len(columns) < 6:
            continue
        bars.append(
            IndexBar(
                time=datetime.strptime(columns[0], "%Y%m%d"),
                open=float(columns[1]),
                high=float(columns[2]),
                low=float(columns[3]),
                close=float(columns[4]),
                volume=int(float(columns[5])),
            )
        )
    return bars


def extract_zip_first_member(content: bytes) -> bytes:
    try:
        with zipfile.ZipFile(BytesIO(content)) as archive:
            for name in archive.namelist():
                return archive.read(name)
    except zipfile.BadZipFile:
        return content
    return b""


def parse_krx_master_bytes(content: bytes, exchange: str) -> list[dict[str, str]]:
    symbols: list[dict[str, str]] = []
    for line_bytes in content.splitlines():
        if len(line_bytes) < 61:
            continue
        code = line_bytes[0:9].decode("euc-kr", errors="ignore").strip()
        name = line_bytes[21:61].decode("euc-kr", errors="ignore").strip()
        if len(code) > 6:
            code = code[-6:]
        if code and name and code.isdigit():
            symbols.append(
                {
                    "code": code,
                    "name": name,
                    "exchange": exchange,
                }
            )
    return symbols


def _atomic_write(destination: Path, content: bytes) -> None:
    # Readers share these files; replace atomically so none sees a torn write.
    tmp = destination.with_name(f".{destination.name}.{uuid4().hex}.tmp")
    try:
        tmp.write_bytes(content)
        os.replace(tmp, destination)
    except BaseException:
        tmp.unlink(missing_ok=True)
        raise


def append_krx_symbol_properties(path: Path, symbols: list[dict[str, str]]) -> int:
    preserved_lines: list[str] = []
    krx_by_code: dict[str, str] = {}
    if path.exists():
        for line in path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            if not line.startswith("krx,"):
                preserved_lines.append(line)
                continue
            columns = line.split(",")
            if len(columns) > 1 and columns[1] not in krx_by_code:
                krx_by_code[columns[1]] = line

    existing_count = len(krx_by_code)
    for symbol in symbols:
        code = symbol["code"]
        if code in krx_by_code:
            continue
        krx_by_code[code] = f"krx,{code},equity,{symbol['name']},KRW,1,1,1,{code},1,1,1"

    rewritten = preserved_lines + list(krx_by_code.values())
    _atomic_write(path, ("\n".join(rewritten) + "\n").encode("utf-8"))
    return len(krx_by_code) - existing_count


def ensure_runtime_support_files(data_dir: Path) -> None:
    """Lean 런타임이 기대하는 최소 보조 데이터 경로를 보장"""
    interest_rate_dir = data_dir / "alternative" / "interest-rate" / "usa"
    interest_rate_dir.mkdir(parents=True, exist_ok=True)
    interest_rate_file = interest_rate_dir / "interest-rate.csv"
    if not interest_rate_file.exists() or interest_rate_file.stat().st_size == 0:
        interest_rate_file.write_text(
            "DATE,PCREDIT8\n2000-01-01,0.00\n",
            encoding="utf-8",
        )

    for path in [
        data_dir / "equity" / "usa" / "map_files",
        data_dir / "equity" / "usa" / "factor_files",
        data_dir / "equity" / "krx" / "map_files",
        data_dir / "equity" / "krx" / "factor_files",
    ]:
        path.mkdir(parents=True, exist_ok=True)


class LeanBacktestService:
    def __init__(
        self,
        *,
        gateway: GatewayClient,
        jobs: JobStore,
        workspace_root: Path,
        data_root: Path,
        timeout_seconds: int = 900,
        image_pull_timeout_seconds: int = 1800,
        max_concurrent_runs: int = 2,
        candle_store: HistoricalCandleStore | None = None,
    ) -> None:
        self.gateway = gateway
        # 데스크·워치봇이 쓰는 파일 캔들 스토어. 일봉 40년치, 1분봉 1년치가
        # 이미 쌓여 있어 **일봉이든 분봉이든 여기가 1차 소스**다.
        self.candle_store = candle_store or HistoricalCandleStore(
            data_root,
            os.environ.get("CORE_ENGINE_URL", "http://core-engine:2998"),
        )
        self.jobs = jobs
        self.workspace_root = workspace_root
        self.data_root = data_root
        self.timeout_seconds = timeout_seconds
        self.image_pull_timeout_seconds = image_pull_timeout_seconds
        self.max_concurrent_runs = max(1, min(int(max_concurrent_runs), 8))
        self.support_cache_root = self.workspace_root / "_support_cache"
        self._lean_runtime_lock = asyncio.Lock()
        self._support_files_lock = asyncio.Lock()
        self._active_tasks: dict[str, asyncio.Task[None]] = {}
        self._lean_run_semaphore = asyncio.Semaphore(self.max_concurrent_runs)
        self._stale_cleanup_done = False

    async def submit(self, request: BacktestRunRequest) -> str:
        strategy_yaml = await self._resolve_yaml(request)
        await asyncio.to_thread(prepare_lean_strategy, strategy_yaml, request)
        instruments = {}
        if detect_market(request.symbols) == "krx":
            try:
                instruments = load_krx_instruments(self.data_root, request.symbols, request.start_date, request.end_date)
            except ValueError as exc:
                raise LeanBacktestError(with_code("KRX_TICK_METADATA_UNAVAILABLE", str(exc))) from exc
        # 비용 기본값을 정할 수 없으면 작업을 만들기 전에 거부한다.
        resolve_lean_costs(request, instruments, load_us_cost_catalog(self.data_root))
        # Pin the checked saved document; the background job must execute these bytes.
        request = request.model_copy(update={"yaml_content": strategy_yaml})
        strategy_name = request.strategy_id.strip() or "custom_yaml"
        job_id = f"lean-{datetime.now(UTC).strftime('%Y%m%d%H%M%S')}-{uuid4().hex[:8]}"
        await self.jobs.create(
            job_id=job_id,
            strategy_name=strategy_name,
            symbols=request.symbols,
            start_date=request.start_date,
            end_date=request.end_date,
            interval=request.interval,
        )
        self._active_tasks[job_id] = asyncio.create_task(self._run_job(job_id, request))
        return job_id

    async def get_jobs(self) -> list[dict[str, Any]]:
        rows = await self.jobs.list()
        for row in rows:
            if row.get("error"):
                row["error_code"], row["error"] = user_error(row["error"], "job")
        return rows

    async def get_status(self, job_id: str) -> dict[str, Any] | None:
        job = await self.jobs.get(job_id)
        if job is None:
            return None
        snapshot = job.snapshot()
        if snapshot.get("error"):
            snapshot["error_code"], snapshot["error"] = user_error(snapshot["error"], "job")
        return snapshot

    async def get_result(self, job_id: str) -> dict[str, Any] | None:
        job = await self.jobs.get(job_id)
        if job is None:
            return None
        return job.result

    async def delete(self, job_id: str) -> bool:
        deleted = await self.jobs.delete(job_id)
        if deleted is None:
            return False
        task = self._active_tasks.pop(job_id, None)
        if task is not None:
            task.cancel()
        # The LEAN container outlives the cancelled task; remove it explicitly.
        await asyncio.to_thread(LeanExecutor._remove_container, lean_container_name(job_id))
        shutil.rmtree(self._job_workspace_root(job_id), ignore_errors=True)
        return True

    async def cancel(self, job_id: str) -> str:
        """queued/running 만 cancelled 로 전이한다. 반환: cancelled / not_found / conflict(상태 불변)."""
        outcome = await self.jobs.cancel(job_id)
        if outcome != "cancelled":
            return outcome
        task = self._active_tasks.pop(job_id, None)
        if task is not None:
            task.cancel()
        # LEAN 컨테이너는 태스크 취소 뒤에도 남으므로 직접 중지·제거한다.
        await asyncio.to_thread(LeanExecutor._remove_container, lean_container_name(job_id))
        return "cancelled"

    async def _run_job(self, job_id: str, request: BacktestRunRequest) -> None:
        try:
            await self._run_job_body(job_id, request)
        except asyncio.CancelledError:
            # delete() cancelled this job; it must not be resurrected.
            logger.info("LEAN backtest cancelled: job=%s", job_id)
        finally:
            self._active_tasks.pop(job_id, None)

    async def _run_job_body(self, job_id: str, request: BacktestRunRequest) -> None:
        try:
            await self.jobs.update(
                job_id, state="running", progress=5, append_log="백테스트를 시작했습니다."
            )
            result = await self._perform_backtest(job_id, request)
            await self.jobs.update(
                job_id,
                state="completed",
                progress=100,
                result=result,
                strategy_name=result.get("strategy_name"),
                append_log="백테스트가 완료되었습니다.",
            )
        except Exception as exc:
            logger.exception("LEAN backtest failed: job=%s", job_id)
            await self.jobs.update(
                job_id,
                state="failed",
                progress=100,
                error=str(exc),
                append_log="백테스트에 실패했습니다. 실행 조건을 확인한 뒤 다시 실행해 주세요.",
            )

    async def _perform_backtest(
        self, job_id: str, request: BacktestRunRequest
    ) -> dict[str, Any]:
        from .basis_changes import BasisChangeInput, current as basis_current
        from .provider_gaps import GapInput, current
        try:
            gaps = GapInput(self.data_root, request)
        except ValueError as exc:
            raise LeanBacktestError(str(exc)) from exc
        token = current.set(gaps)
        basis_token = basis_current.set(BasisChangeInput(self.data_root))
        from .equity_data import execution_as_of, execution_order_window
        from .preroll import current as preroll
        preroll_token = preroll.set(None)
        as_of_token = execution_as_of.set(datetime.now(UTC))
        window_token = execution_order_window.set(request.order_window)
        try:
            result = await self._perform_backtest_with_input(job_id, request)
            result['provider_gaps'] = gaps.result()
            return result
        finally:
            execution_order_window.reset(window_token)
            execution_as_of.reset(as_of_token)
            preroll.reset(preroll_token)
            basis_current.reset(basis_token)
            current.reset(token)

    async def _perform_backtest_with_input(self, job_id, request):
        validate_lean_market_context(request)
        # Phase-0 profiling: per-stage wall-clock so the real bottleneck (LEAN cold
        # start vs data prep vs codegen vs report) is measured on each run and surfaced
        # in the job log + result.stage_timings.
        timings: dict[str, float] = {}
        _t0 = time.perf_counter()
        _stage = _t0
        start_date = date.fromisoformat(request.start_date)
        end_date = date.fromisoformat(request.end_date)
        market = detect_market(request.symbols)
        strategy_yaml = await self._resolve_yaml(request)
        schema, _ = await asyncio.to_thread(prepare_lean_strategy, strategy_yaml, request)
        risk_policy = schema.risk.policy
        await self.jobs.update(job_id, progress=15, append_log="전략 파일을 확인했습니다.")
        strategy_name = (
            getattr(schema, "name", None)
            or getattr(schema, "id", None)
            or request.strategy_id
            or "custom_yaml"
        )
        await self.jobs.update(
            job_id,
            strategy_name=strategy_name,
            append_log="전략을 확인했습니다.",
        )

        workspace = await asyncio.to_thread(self._prepare_workspace, job_id)
        await self.jobs.update(job_id, progress=25, append_log="백테스트 작업 공간을 준비했습니다.")
        await self.jobs.update(
            job_id, progress=30, append_log="실행에 필요한 파일을 준비하고 있습니다."
        )
        await self._prepare_support_files(workspace)
        await self.jobs.update(job_id, progress=35, append_log="실행에 필요한 파일을 준비했습니다.")
        timings["prepare"] = time.perf_counter() - _stage
        _stage = time.perf_counter()

        from .equity_data import execution_as_of
        from .preroll import Preparation, strategy_requirements
        from .preroll import current as preroll
        interval = normalize_interval(request.interval)
        requirements = await asyncio.to_thread(
            strategy_requirements, strategy_yaml, request.param_overrides, interval,
            "kr" if market == "krx" else "us",
        )
        input_session = ("regular" if request.uses_chronological_minutes else request.session)
        preparation = Preparation(requirements, start_date, end_date, market, interval,
                                  input_session, execution_as_of.get() or datetime.now(UTC))
        preroll.set(preparation)

        from kis_backtest.codegen.generator import collect_series_references
        references = collect_series_references(schema)
        series_refs = [(target, interval if tf == "context" else tf)
                       for (target, tf), kinds in references.items() if kinds != {"forming"}]

        extra_series = sorted({t for t, _ in series_refs if t and t != "self"})
        if extra_series:
            await self.jobs.update(
                job_id, append_log="전략에 필요한 추가 시세 데이터를 확인하고 있습니다."
            )

        if market == "krx":
            await self.jobs.update(
                job_id, progress=40, append_log="국내 주식 시세 데이터를 준비하고 있습니다."
            )
            data_warnings = await self._prepare_krx_data(
                job_id=job_id,
                workspace=workspace,
                symbols=request.symbols,
                start_date=start_date,
                end_date=end_date,
                interval=request.interval,
                mode=request.mode,
                series_refs=series_refs,
                signal_start=start_date,
            )
        else:
            await self.jobs.update(
                job_id, progress=40, append_log="미국 주식 시세 데이터를 준비하고 있습니다."
            )
            with collect_identity_warnings() as identity_warnings:
                data_warnings = await self._prepare_us_data(
                    workspace=workspace,
                    symbols=request.symbols,
                    start_date=start_date,
                    end_date=end_date,
                    interval=request.interval,
                    mode=request.mode,
                    series_refs=series_refs,
                    signal_start=start_date,
                )
            data_warnings.extend(identity_warnings)
        from .forming import prepare_forming
        if market == "us":
            with collect_identity_warnings() as forming_warnings:
                await prepare_forming(self.candle_store, workspace, request.symbols, references,
                                      interval, preparation.data_start, end_date,
                                      market, self._load_equity_intraday)
            data_warnings.extend(forming_warnings)
        else:
            await prepare_forming(self.candle_store, workspace, request.symbols, references,
                                  interval, preparation.data_start, end_date,
                                  market, self._load_equity_intraday)
        benchmark_symbol = await self._prepare_result_benchmark_data(
            job_id, workspace, market, request.interval, start_date, end_date,
            self._result_benchmark(market, request.symbols, request.interval, request.benchmark_target),
        )
        from .basis_changes import current as basis_changes
        basis_input = basis_changes.get()
        if basis_input is not None:
            data_warnings.extend(basis_input.warnings())
        for warning in data_warnings:
            await self.jobs.update(job_id, append_log=warning)
        from .provider_gaps import current
        try:
            await current.get().require_signal(self.candle_store)
        except ValueError as exc:
            raise LeanBacktestError(str(exc)) from exc
        from kis_backtest.codegen.generator import validate_daily_moving_average_periods
        for symbol in request.symbols:
            try:
                validate_daily_moving_average_periods(
                    schema, interval, available_bars=preparation.available_bars_for_symbol(symbol))
            except ValueError as exc:
                raise LeanBacktestError(str(exc)) from exc
        await self.jobs.update(job_id, progress=55, append_log="시세 데이터를 준비했습니다.")
        timings["data_prep"] = time.perf_counter() - _stage
        _stage = time.perf_counter()

        krx_instruments = (load_krx_instruments(
            self.data_root, request.symbols, request.start_date, request.end_date
        ) if market == "krx" else {})
        costs = resolve_lean_costs(request, krx_instruments, load_us_cost_catalog(self.data_root))
        config = CodeGenConfig(
            market=market,
            session=request.session,
            interval=request.interval,
            benchmark_symbol=benchmark_symbol,
            symbol_markets=(
                load_krx_symbol_markets(self.data_root, request.symbols)
                if market == "krx"
                else None
            ),
            krx_instruments=krx_instruments,
            currency=costs.currency,
            commission_rates=costs.commission_rates,
            sell_tax_schedule=costs.sell_tax_schedule,
            us_sell_fees=costs.us_sell_fees,
            slippage=costs.slippage,
            initial_capital=request.initial_capital,
            # 데이터는 프리롤 시작일부터 읽고, 매매는 요청 시작일부터.
            data_start_date=preparation.data_start.isoformat(),
        )
        benchmark_warnings: list[str] = []
        benchmark_snapshot = await self._prepare_runtime_benchmark_data(
            workspace,
            schema,
            config,
            request.symbols,
            start_date,
            end_date,
            warnings=benchmark_warnings,
        )
        config.data_start_date = preparation.data_start.isoformat()
        data_warnings.extend(benchmark_warnings)
        for warning in benchmark_warnings:
            await self.jobs.update(job_id, append_log=warning)
        if benchmark_snapshot:
            await self.jobs.update(
                job_id,
                append_log="시장 대비 성과 계산에 사용할 비교 지수를 확인했습니다.",
            )
        code = await asyncio.to_thread(
            LeanCodeGenerator(schema, config=config).generate,
            request.symbols,
            request.start_date,
            request.end_date,
            request.initial_capital,
        )
        project = await asyncio.to_thread(
            self._materialize_project,
            workspace,
            job_id,
            request,
            market,
            config.currency,
            strategy_yaml,
            code,
            costs,
        )
        await self.jobs.update(
            job_id, progress=70, append_log="백테스트 실행을 준비했습니다."
        )
        timings["codegen"] = time.perf_counter() - _stage
        _stage = time.perf_counter()
        await self._ensure_lean_ready(job_id)
        await self.jobs.update(
            job_id, progress=80, append_log="백테스트를 실행하고 있습니다."
        )
        lean_run = await self._execute_lean_with_limit(job_id, project)
        await self.jobs.update(
            job_id, progress=92, append_log="연산을 마쳤습니다. 결과를 정리하고 있습니다."
        )
        timings["lean_exec"] = time.perf_counter() - _stage
        _stage = time.perf_counter()
        await self.jobs.update(job_id, progress=96, append_log="백테스트 결과를 정리하고 있습니다.")
        result = await asyncio.to_thread(
            self._format_result,
            lean_run,
            strategy_name,
            request,
            market,
            workspace,
            costs,
        )
        timings["format"] = time.perf_counter() - _stage
        timings["total"] = time.perf_counter() - _t0
        breakdown = " ".join(
            f"{name}={seconds:.2f}s" for name, seconds in timings.items()
        )
        await self.jobs.update(job_id, append_log="백테스트 결과 정리를 마쳤습니다.")
        if isinstance(result, dict):
            if preparation.diagnostics:
                result["preroll_diagnostics"] = preparation.diagnostics
            result.setdefault("assumptions", {})["effective_risk_policy"] = risk_policy
            result["stage_timings"] = {
                name: round(seconds, 3) for name, seconds in timings.items()
            }
            warning_files = sorted((lean_run.project.project_dir / "backtests").rglob("data_warnings.json"))
            if warning_files:
                data_warnings.extend(json.loads(warning_files[-1].read_text()))
            if not is_daily_interval(request.interval) and not result.get("benchmark_curve"):
                data_warnings.append(MINUTE_BENCHMARK_WARNING)
            if data_warnings:
                # Rust `BacktestResult.data_warnings` 와 같은 형태 — 두 엔진의
                # 결과 소비자(3001 UI·게이트웨이)가 같은 필드를 본다.
                result["data_warnings"] = data_warnings
        return result

    async def _execute_lean_with_limit(
        self, job_id: str, project: LeanProject
    ) -> LeanRun:
        await self.jobs.update(
            job_id,
            append_log="다른 백테스트가 끝나기를 기다리고 있습니다.",
        )
        async with self._lean_run_semaphore:
            await self.jobs.update(job_id, append_log="백테스트 실행 차례가 되었습니다.")
            return await asyncio.to_thread(
                LeanExecutor.run,
                project,
                False,
                self.timeout_seconds,
            )

    async def recover_stale_lean_containers(self) -> int:
        """Remove only containers carrying this service's ownership label."""
        async with self._lean_runtime_lock:
            if self._stale_cleanup_done:
                return 0
            removed = await asyncio.to_thread(LeanExecutor.cleanup_stale_containers)
            self._stale_cleanup_done = True
            return removed

    async def _resolve_yaml(self, request: BacktestRunRequest) -> str:
        if request.yaml_content.strip():
            return request.yaml_content
        try:
            return await self.gateway.fetch_strategy_yaml(request.strategy_id)
        except httpx.HTTPError as exc:
            logger.exception("Strategy YAML fetch failed")
            raise LeanBacktestError("전략 파일을 불러오지 못했습니다. 전략 목록을 새로고침하고 다시 선택해 주세요. 계속 실패하면 운영자 런북에 따라 서비스 연결 상태를 점검해 주세요.") from exc

    def _prepare_workspace(self, job_id: str) -> JobWorkspace:
        root = self._job_workspace_root(job_id)
        data_dir = root / "data"
        project_dir = root / "projects" / job_id
        output_dir = project_dir / "backtests"
        for path in [
            data_dir / "market-hours",
            data_dir / "symbol-properties",
            data_dir / "alternative" / "interest-rate" / "usa",
            data_dir / "equity" / "krx" / "daily",
            data_dir / "equity" / "krx" / "minute",
            data_dir / "equity" / "krx" / "map_files",
            data_dir / "equity" / "krx" / "factor_files",
            data_dir / "equity" / "usa" / "daily",
            data_dir / "equity" / "usa" / "minute",
            data_dir / "equity" / "usa" / "map_files",
            data_dir / "equity" / "usa" / "factor_files",
            data_dir / "index" / "krx" / "daily",
            project_dir,
            output_dir,
        ]:
            path.mkdir(parents=True, exist_ok=True)
        ensure_runtime_support_files(data_dir)
        (root / "lean.json").write_text(
            json.dumps(
                {
                    "data-folder": "./data",
                    "results-destination-folder": "./results",
                    "engine-type": "local",
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        return JobWorkspace(
            root=root, data_dir=data_dir, project_dir=project_dir, output_dir=output_dir
        )

    async def _prepare_support_files(self, workspace: JobWorkspace) -> None:
        async with self._support_files_lock:
            await self._prepare_support_files_locked(workspace)

    async def _prepare_support_files_locked(self, workspace: JobWorkspace) -> None:
        market_hours = (
            self.support_cache_root
            / "data"
            / "market-hours"
            / "market-hours-database.json"
        )
        symbol_props = (
            self.support_cache_root
            / "data"
            / "symbol-properties"
            / "symbol-properties-database.csv"
        )
        await self._download_if_missing(
            market_hours,
            f"{LEAN_RAW_BASE}/market-hours/market-hours-database.json",
        )
        await self._download_if_missing(
            symbol_props,
            f"{LEAN_RAW_BASE}/symbol-properties/symbol-properties-database.csv",
        )
        await self._augment_krx_symbol_properties(symbol_props)
        shutil.copy2(
            market_hours,
            workspace.data_dir / "market-hours" / market_hours.name,
        )
        shutil.copy2(
            symbol_props,
            workspace.data_dir / "symbol-properties" / symbol_props.name,
        )
        ensure_runtime_support_files(workspace.data_dir)

    async def _download_if_missing(self, destination: Path, url: str) -> None:
        if destination.exists() and destination.stat().st_size > 0:
            return
        destination.parent.mkdir(parents=True, exist_ok=True)
        async with httpx.AsyncClient(timeout=120.0) as client:
            response = await client.get(url)
            response.raise_for_status()
            _atomic_write(destination, response.content)

    async def _augment_krx_symbol_properties(self, symbol_props_path: Path) -> None:
        symbol_props_path.parent.mkdir(parents=True, exist_ok=True)
        for exchange, url in KIS_MASTER_URLS.items():
            content = await self._download_bytes(
                self.support_cache_root / "master" / f"{exchange}.mst",
                url,
            )
            master_bytes = extract_zip_first_member(content)
            symbols = parse_krx_master_bytes(master_bytes, exchange)
            append_krx_symbol_properties(symbol_props_path, symbols)

    async def _download_bytes(self, destination: Path, url: str) -> bytes:
        if destination.exists() and destination.stat().st_size > 0:
            return destination.read_bytes()
        destination.parent.mkdir(parents=True, exist_ok=True)
        async with httpx.AsyncClient(timeout=120.0) as client:
            response = await client.get(url)
            response.raise_for_status()
            _atomic_write(destination, response.content)
            return response.content

    async def _prepare_krx_data(
        self,
        *,
        job_id: str,
        workspace: JobWorkspace,
        symbols: list[str],
        start_date: date,
        end_date: date,
        interval: str,
        mode: str,
        series_refs: list[tuple[str, str]] | None = None,
        signal_start: date | None = None,
    ) -> list[str]:
        """워크스페이스에 CSV 를 싣고, 데이터 품질 경고 목록을 돌려준다.

        경고는 **요청 구간**(`signal_start` 이후 — 프리롤 제외)의 감자·재상장
        점프다. 프리롤의 점프는 지표만 물들이고 손익에 직접 닿지 않는다.
        """
        data_warnings: list[str] = []

        if is_daily_interval(interval):
            data_warnings.extend(await self._prepare_equity_daily(
                workspace, symbols, start_date, end_date, interval, mode, "krx", signal_start,
                series_refs=series_refs,
            ))
            return data_warnings

        return await self._prepare_equity_intraday(
            workspace, symbols, start_date, end_date, interval, mode, "krx",
            series_refs, signal_start,
        )

    async def _prepare_equity_intraday(
        self, workspace, symbols, start_date, end_date, interval, mode, market,
        series_refs=None, signal_start=None,
    ) -> list[str]:
        warnings = []
        for symbol in symbols:
            bars = await self._load_equity_intraday(symbol, start_date, end_date, interval, market,
                                                    prepare_primary=True)
            window = [b for b in bars if signal_start is None or b.time.date() >= signal_start]
            warnings.extend(scan_corporate_event_jumps(window, symbol))
            from .provider_gaps import current
            if current.get() is not None:
                bars = current.get().final_bars(symbol, bars, normalize_interval(interval))
            write_equity_csv(
                bars, workspace.data_dir / "equity" / EQUITY_INPUTS[market]["store"]
                / "minute" / f"{symbol.lower()}.csv", daily=False, market=market,
            )
        await self._prepare_auxiliary_data(workspace, symbols, series_refs, interval, start_date, end_date, market)
        return warnings

    async def _prepare_auxiliary_data(self, workspace, symbols, series_refs, interval, start_date, end_date, market):
        from .auxiliary import prepare
        try:
            await prepare(self.candle_store, workspace, symbols, series_refs or [],
                          normalize_interval(interval), start_date,
                          end_date, equity_market=market, equity_source_reader=self._read_equity_intraday)
        except (CandleStoreError, ValueError) as exc:
            raise LeanBacktestError(with_code("SERIES_INPUT_UNAVAILABLE: auxiliary", str(exc))) from exc

    async def _prepare_runtime_benchmark_data(
        self,
        workspace: JobWorkspace,
        schema,
        config: CodeGenConfig,
        symbols: list[str],
        start_date: date,
        end_date: date,
        *,
        warnings: list[str] | None = None,
    ) -> dict[tuple[str, str], str]:
        """Project available benchmark rows; missing values leave only their nodes unready."""
        def notice(message):
            message = f"{message} 해당 비교 지표는 값 없음으로 실행합니다."
            logger.warning(message)
            if warnings is not None:
                warnings.append(message)

        resolved = resolve_runtime_benchmark_targets(schema, config, symbols)
        if not resolved:
            return {}

        from kis_backtest.codegen.generator import collect_indicator_series

        from .auxiliary import visible_rows
        from .preroll import current, market_clock
        prep = current.get()
        base_timeframe = normalize_interval(config.interval)
        scopes = {alias: (target, base_timeframe if tf == 'context' else normalize_interval(tf))
                  for alias, (target, tf) in collect_indicator_series(schema).items()}
        def scope(alias):
            return scopes.get(alias, ('self', base_timeframe))
        def auxiliary_scope(alias):
            return scope(alias) != ('self', base_timeframe)
        timeframe = base_timeframe
        market = "us" if config.market == "us" else "krx"
        required_by_target: dict[tuple[str, str, bool], int] = {}
        benchmark_targets = {}
        indicator_periods = {
            (indicator.alias or indicator.id): max(
                int(indicator.params.get("period", 252)), 2
            )
            for indicator in schema.get_unique_indicators()
            if indicator.id in {"beta", "alpha"}
        }
        for (_symbol, alias), target in resolved.items():
            key = (target, scope(alias)[1], auxiliary_scope(alias))
            indicator = next(indicator for indicator in schema.get_unique_indicators()
                             if (indicator.alias or indicator.id) == alias)
            benchmark_targets.setdefault(key, set()).add(indicator.benchmark_target or "auto")
            required_by_target[key] = max(
                required_by_target.get(key, 0),
                indicator_periods[alias] + 1,
            )

        daily = is_daily_interval(timeframe)
        benchmark_stamps_by_target: dict[tuple[str, str, bool], set[str]] = {}
        for (target, timeframe, auxiliary_scope_enabled), required in sorted(required_by_target.items()):
            daily = is_daily_interval(timeframe)
            try:
                stored = await self.candle_store.fetch_index(
                    market=market,
                    symbol=target,
                    timeframe=timeframe,
                    start_date=start_date,
                    end_date=end_date,
                    **({"execution": True} if prep is not None else {}),
                )
            except CandleStoreRangeError as exc:
                notice(f"비교 지수 {target} 자료 없음: {exc}")
                stored = []

            if prep is not None:
                projected = await asyncio.to_thread(
                    prep.select, stored, market, target, timeframe, target,
                    benchmark_targets=benchmark_targets[(target, timeframe, auxiliary_scope_enabled)],
                )
            else:
                projected = (await visible_rows(self.candle_store, stored, target, timeframe,
                             base_timeframe, start_date, end_date, market) if auxiliary_scope_enabled
                             else [(bar, None) for bar in stored])
            converted: list[str] = []
            for bar, visible_at in projected:
                values = [bar.open, bar.high, bar.low, bar.close, bar.volume]
                if (
                    not all(math.isfinite(float(value)) for value in values)
                    or bar.close <= 0
                ):
                    continue
                if visible_at is None:
                    stamp = bar.time.strftime("%Y%m%d" if daily else "%Y%m%d %H:%M")
                else:
                    clock = market_clock(market, base_timeframe)
                    fmt = "%Y%m%d %H:%M:%S" if daily or auxiliary_scope_enabled else "%Y%m%d %H:%M"
                    stamp = datetime.fromtimestamp(visible_at, clock).strftime(fmt)
                converted.append(stamp + "," + ",".join(str(value) for value in values))
            if len(converted) < required and (prep is None or len(converted) < len(projected)):
                notice(f"비교 지수 {target}의 유효 캔들이 {len(converted)}/{required}개입니다.")

            destination = (
                workspace.data_dir / "index" / market / timeframe / (f"{target}.aux.csv" if auxiliary_scope_enabled else f"{target}.csv")
            )
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text("\n".join(converted) + "\n", encoding="utf-8")
            benchmark_stamps_by_target[(target, timeframe, auxiliary_scope_enabled)] = {
                line.split(",", 1)[0] for line in converted
            }

        # 총 봉 수만 확인하면 요청 구간 밖의 지수 행으로 capability가 통과한 뒤
        # 실제 실행에서는 beta/alpha가 전 구간 NaN이 될 수 있다. LEAN에 싣는
        # primary CSV와 정확히 같은 timestamp 교집합을 종목·alias별로 확인한다.
        equity_market = "usa" if market == "us" else "krx"
        equity_period = "daily" if is_daily_interval(base_timeframe) else "minute"
        for (symbol, alias), target in sorted(resolved.items()):
            source = (
                workspace.data_dir
                / "equity"
                / equity_market
                / equity_period
                / f"{symbol.lower()}.csv"
            )
            source_target, timeframe = scope(alias)
            if (source_target, timeframe) != ('self', base_timeframe):
                source = workspace.data_dir / 'auxiliary' / LeanCodeGenerator._series_key(source_target, timeframe) / f'{symbol.lower()}.csv'
            try:
                asset_lines = source.read_text(encoding="utf-8").splitlines()
            except FileNotFoundError:
                asset_lines = []
            asset_stamps: set[str] = set()
            for line in asset_lines:
                columns = line.split(",")
                if len(columns) not in (6, 10):
                    continue
                try:
                    close = float(columns[4])
                except ValueError:
                    continue
                if math.isfinite(close) and close > 0:
                    asset_stamps.add(columns[0])
            required = indicator_periods[alias] + 1
            benchmark_stamps = benchmark_stamps_by_target.get((target, timeframe, auxiliary_scope(alias)), set())
            intersections = len(asset_stamps.intersection(benchmark_stamps))
            # Physical preparation shortfalls already have a structured
            # diagnostic. Periods with ample rows but mismatched clocks still
            # need the separate intersection notice.
            if intersections < required and (prep is None or min(len(asset_stamps), len(benchmark_stamps)) >= required):
                notice(f"{symbol}/{alias}와 비교 지수 {target}의 같은 시각 유효 종가가 {intersections}/{required}개입니다.")
        return resolved

    async def _prepare_us_data(
        self, *, workspace, symbols, start_date, end_date, interval, mode,
        series_refs=None, signal_start=None,
    ) -> list[str]:
        if is_daily_interval(interval):
            return await self._prepare_equity_daily(
                workspace, symbols, start_date, end_date, interval, mode, "us", signal_start,
                series_refs=series_refs,
            )
        return await self._prepare_equity_intraday(
            workspace, symbols, start_date, end_date, interval, mode, "us",
            series_refs, signal_start,
        )

    async def _prepare_equity_daily(
        self, workspace, symbols, start_date, end_date, interval, mode, market, signal_start=None,
        series_refs=None,
    ) -> list[str]:
        from .preroll import current
        prep = current.get()
        warnings = []
        from .basis_changes import current as basis_changes
        basis_input = basis_changes.get()
        period = {"1d": "D", "1w": "W", "1mo": "M", "1y": "Y"}[normalize_interval(interval)]
        for symbol in symbols:
            bars = await self._load_equity_daily(symbol, start_date, end_date, interval, market)
            if basis_input is not None:
                basis_input.observe(market, symbol, period)
            try:
                if prep is not None:
                    projected = await asyncio.to_thread(
                        prep.select, bars, market, symbol, normalize_interval(interval), "self",
                    )
                    from .provider_gaps import current as provider_gaps
                    gap_input = provider_gaps.get()
                    if gap_input is not None:
                        period = {"1d": "D", "1w": "W", "1mo": "M", "1y": "Y"}[normalize_interval(interval)]
                        gap_input.observe_prepared(market, symbol, period, bars, projected)
                    bars = [bar.model_copy(update={"time": datetime.fromtimestamp(stamp, UTC).replace(tzinfo=None)})
                            for bar, stamp in projected]
                else:
                    bars = await project_periods(self.candle_store, bars, normalize_interval(interval),
                                                 start_date, end_date, market)
            except (CandleStoreError, ValueError) as exc:
                raise LeanBacktestError(str(exc)) from exc
            window = [bar for bar in bars if signal_start is None or bar.time.date() >= signal_start]
            warnings.extend(scan_corporate_event_jumps(window, symbol))
            from .provider_gaps import current as provider_gaps
            if provider_gaps.get() is not None:
                bars = provider_gaps.get().final_bars(symbol, bars, normalize_interval(interval), derived_daily=False)
            write_equity_csv(bars, workspace.data_dir / "equity" / EQUITY_INPUTS[market]["store"]
                             / "daily" / f"{symbol.lower()}.csv", daily=True, market=market, periodic=True)
        await self._prepare_auxiliary_data(workspace, symbols, series_refs, interval, start_date, end_date, market)
        return warnings

    async def _load_equity_daily(self, symbol, start_date, end_date, interval, market):
        # Official periods are direct inputs, never synthesized from D rows.
        period = {"1d": "D", "1w": "W", "1mo": "M", "1y": "Y"}[normalize_interval(interval)]
        try:
            bars = await self.candle_store.fetch_equity(
                market=market, symbol=symbol, timeframe=period,
                start_date=start_date, end_date=end_date, execution=True,
            )
            from .preroll import current
            return bars if current.get() is not None else [bar for bar in bars if label_in_requested_window(
                bar.time, start_date, end_date, timeframe=period)]
        except CandleStoreError as exc:
            kind = EQUITY_INPUTS[market]["name"] + " 일봉" if period == "D" else "주식 기간봉"
            raise LeanBacktestError(candle_store_guidance(exc, symbol, kind)) from exc

    async def _read_equity_intraday(self, symbol, start_date, end_date, interval, market):
        profile = EQUITY_INPUTS[market]
        minutes = interval_to_minutes(interval)
        allow_1m_fallback = profile["allow_1m_fallback"]
        native = not allow_1m_fallback
        period = f"{minutes}m" if native else "1m"
        try:
            bars = await self.candle_store.fetch_equity(
                market=market, symbol=symbol, timeframe=period,
                start_date=start_date, end_date=end_date, execution=True,
            )
            return bars, project_minutes(bars, minutes, market, native=native), period
        except (CandleStoreError, ValueError) as exc:
            if isinstance(exc, CandleStoreError):
                message = candle_store_guidance(exc, symbol, profile["name"] + " 분봉")
                if native and isinstance(exc, CandleStoreRangeError):
                    message = f"historical_data_unavailable: native minute backing required: {period}. {message}"
                raise LeanBacktestError(message) from exc
            raise LeanBacktestError(str(exc)) from exc

    async def _load_equity_intraday(self, symbol, start_date, end_date, interval, market, *, prepare_primary=False):
        bars, projected, period = await self._read_equity_intraday(symbol, start_date, end_date, interval, market)
        from .preroll import current
        prep = current.get()
        if prep is None or not prepare_primary:
            return projected
        try:
            selected = await asyncio.to_thread(
                prep.select, projected, market, symbol, normalize_interval(interval), "self", minute_end_label=True,
            )
        except ValueError as exc:
            raise LeanBacktestError(str(exc)) from exc
        from .provider_gaps import current as provider_gaps
        if provider_gaps.get() is not None:
            provider_gaps.get().observe_prepared(
                market, symbol, period, bars, selected, minutes=interval_to_minutes(interval),
            )
        return [bar for bar, _ in selected]

    async def _read_candle_store(
        self, symbol: str, period: str, start_date: date, end_date: date
    ) -> list[Bar]:
        """Checked KRX store read; errors stay explicit and open no fallback."""
        return await self.candle_store.fetch_equity(
            market="krx",
            symbol=symbol,
            timeframe=period,
            start_date=start_date,
            end_date=end_date,
        )

    async def _load_or_fetch_krx_daily(
        self,
        symbol: str,
        start_date: date,
        end_date: date,
        mode: str,
    ) -> list[Bar]:
        return await self._load_equity_daily(symbol, start_date, end_date, "1d", "krx")

    async def _load_or_fetch_krx_intraday(
        self, symbol, start_date, end_date, interval, mode,
    ) -> list[Bar]:
        return await self._load_equity_intraday(symbol, start_date, end_date, interval, "krx")

    def _result_benchmark(
        self, market: str, symbols: list[str], interval: str = "1d", benchmark_target: str | None = None,
    ) -> dict[str, str] | None:
        """Rust `ResultBenchmark::resolve` 와 같은 단일 규칙(미장 SPX · 전종목 KOSDAQ → KOSDAQ · 그 외 KOSPI).

        `None`: 그 분봉 비교 지수는 제공하지 않는다(미장 S&P 500 분봉).
        """
        markets = load_krx_symbol_markets(self.data_root, symbols) if market == "krx" else None
        return resolve_result_benchmark(market, symbols, markets, interval, benchmark_target)

    async def _prepare_result_benchmark_data(
        self, job_id, workspace, market, interval, start_date, end_date, benchmark=None,
    ) -> str | None:
        benchmark = benchmark or RESULT_BENCHMARKS[market]
        # Daily index data are not an intraday comparison feed. Never let LEAN
        # substitute its default SPY subscription when the index is unavailable.
        if not is_daily_interval(interval):
            await self.jobs.update(job_id, append_log="분봉 백테스트에는 비교 지수를 제공하지 않습니다.")
            return None
        from .result_benchmark import load
        try:
            bars = await load(self.candle_store, self.data_root, market, start_date, end_date, benchmark)
            if not bars:
                raise ValueError("empty benchmark")
        except (CandleStoreError, OSError, ValueError) as exc:
            logger.warning("Result benchmark unavailable (%s): %s", market, exc)
            await self.jobs.update(
                job_id, append_log="비교 지수 데이터를 불러오지 못해 시장 대비 성과를 계산하지 않았습니다.",
            )
            return None
        # Rust report::load_benchmark_curve uses the last in-range date and
        # the requested end date; exactly 14 calendar days is still available.
        if bars[-1].time.date() < end_date - timedelta(days=14):
            await self.jobs.update(
                job_id, append_log="비교 지수의 마지막 날짜가 백테스트 종료일보다 14일 넘게 오래되어 시장 대비 성과를 계산하지 않았습니다.",
            )
            return None
        symbol = benchmark["id"]
        write_index_csv(bars, workspace.data_dir / "index" / market / "daily" / f"{symbol}.csv")
        return symbol

    async def _ensure_lean_ready(self, job_id: str) -> None:
        await self.recover_stale_lean_containers()
        async with self._lean_runtime_lock:
            await self.jobs.update(
                job_id, progress=72, append_log="백테스트 실행 환경을 확인하고 있습니다."
            )
            docker_ready = await asyncio.to_thread(LeanExecutor.check_docker)
            if not docker_ready:
                raise LeanBacktestError(
                    "백테스트 실행 환경에 연결하지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 운영자 런북에 따라 백테스트 실행 환경의 연결 상태를 점검해 주세요."
                )
            await self.jobs.update(
                job_id, progress=74, append_log="백테스트 실행 환경이 준비되었습니다."
            )

            await self.jobs.update(
                job_id, progress=76, append_log="백테스트 실행 파일을 확인하고 있습니다."
            )
            image_ready = await asyncio.to_thread(LeanExecutor.check_image)
            if not image_ready:
                await self.jobs.update(
                    job_id,
                    progress=77,
                    append_log="백테스트 실행 파일을 받고 있습니다. 첫 실행은 수 분 걸릴 수 있습니다.",
                )
                pulled = await asyncio.to_thread(
                    LeanExecutor.pull_image,
                    self.image_pull_timeout_seconds,
                )
                if not pulled:
                    raise LeanBacktestError(
                        "백테스트 실행에 필요한 파일을 받지 못했습니다. 잠시 후 다시 시도해 주세요."
                    )
            await self.jobs.update(
                job_id, progress=78, append_log="백테스트 실행 파일이 준비되었습니다."
            )

    def _materialize_project(
        self,
        workspace: JobWorkspace,
        job_id: str,
        request: BacktestRunRequest,
        market: str,
        currency: str,
        strategy_yaml: str,
        code: str,
        costs: ResolvedCosts,
    ) -> LeanProject:
        (workspace.project_dir / "strategy.kis.yaml").write_text(
            strategy_yaml, encoding="utf-8"
        )
        (workspace.project_dir / "main.py").write_text(code, encoding="utf-8")
        (workspace.project_dir / "request.json").write_text(
            json.dumps(request.model_dump(mode="json"), indent=2, ensure_ascii=False),
            encoding="utf-8",
        )
        (workspace.project_dir / "config.json").write_text(
            json.dumps(
                {
                    "algorithm-language": "Python",
                    "market_type": market,
                    "currency": currency,
                    "parameters": {
                        "symbols": ",".join(request.symbols),
                        "start_date": request.start_date,
                        "end_date": request.end_date,
                        "initial_capital": str(request.initial_capital),
                        "commission_rates": json.dumps(costs.commission_rates),
                        "sell_tax_schedule": json.dumps(costs.sell_tax_schedule),
                        "us_sell_fees": json.dumps(costs.us_sell_fees),
                        "slippage": str(costs.slippage),
                        "interval": request.interval,
                    },
                },
                indent=2,
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        data_dir = (
            workspace.data_dir
            / "equity"
            / ("krx" if market == "krx" else "usa")
            / ("daily" if is_daily_interval(request.interval) else "minute")
        )
        return LeanProject(
            run_id=job_id,
            project_dir=workspace.project_dir,
            data_dir=data_dir,
            symbols=request.symbols,
            start_date=request.start_date,
            end_date=request.end_date,
            initial_capital=request.initial_capital,
            market_type=market,
            currency=currency,
        )

    def _format_result(
        self,
        lean_run: LeanRun,
        strategy_name: str,
        request: BacktestRunRequest,
        market: str,
        workspace: JobWorkspace,
        costs: ResolvedCosts,
    ) -> dict[str, Any]:
        if not lean_run.success:
            raise LeanBacktestError("백테스트 연산에 실패했습니다. 실행 조건을 확인한 뒤 다시 실행해 주세요.")
        result = lean_run.load_result()
        stats = lean_run.get_statistics()
        start_equity = parse_lean_value(
            stats.get("Start Equity", request.initial_capital)
        )
        end_equity = parse_lean_value(stats.get("End Equity", request.initial_capital))
        net_profit = end_equity - start_equity
        net_profit_percent = parse_lean_value(stats.get("Net Profit", 0))
        # 요청 시작일. 워밍업 프리롤 구간을 곡선에서 잘라내는 기준이다.
        try:
            signal_start = date.fromisoformat(request.start_date)
        except ValueError:
            signal_start = None
        equity_curve = self._load_equity_curve(
            result,
            request.interval,
            signal_start,
            market,
        )
        # 봉 단위 곡선(알고리즘이 직접 기록)이 있으면 그걸 쓴다. LEAN 차트
        # 곡선은 수천 봉을 백여 포인트로 다운샘플해 분봉 지표를 왜곡한다
        # (5분봉 실측: 표본 156 · sharpe −45 vs 봉 단위 −12). 일봉은 차트
        # 곡선도 봉 단위라 어느 쪽이든 같다.
        bar_curve = self._load_bar_equity_curve(
            lean_run, request.interval, signal_start, market
        )
        if bar_curve:
            equity_curve = bar_curve
        symbol_curves = self._load_symbol_curves(
            workspace=workspace,
            market=market,
            symbols=request.symbols,
            interval=request.interval,
            start_date=request.start_date,
            end_date=request.end_date,
            initial_capital=request.initial_capital,
        )
        result_benchmark = self._result_benchmark(
            market, request.symbols, request.interval, request.benchmark_target)
        if is_daily_interval(request.interval):
            benchmark_curve = self._load_benchmark_curve(
                workspace.data_dir / "index" / market / "daily" / f'{result_benchmark["id"]}.csv',
                request.start_date,
                request.end_date,
            )
        else:
            # 분봉: 저장된 정규장 지수 봉만 읽는다(Rust 와 같은 필터·라벨 정렬, 보간 없음).
            from .result_benchmark import load_intraday
            try:
                benchmark_curve = load_intraday(
                    self.data_root, market, request.interval,
                    date.fromisoformat(request.start_date), date.fromisoformat(request.end_date),
                    result_benchmark,
                )
            except (OSError, ValueError) as exc:
                logger.warning("Intraday result benchmark unavailable (%s): %s", market, exc)
                benchmark_curve = None
        # 지표 표본을 **거래일**로 맞춘다.
        #
        # LEAN equity 곡선은 주말·휴장까지 포함한 달력일이라 같은 백테스트에서
        # 표본이 148개인 반면 Rust 는 99개다. 공식을 통일해도 표본 수가 다르면
        # 연율화 분모(`years = 표본수 / 252`)와 수익률 계열이 달라져 샤프·연율
        # 수익률이 갈린다. 실제 캔들이 있는 날만 남겨 양쪽을 같게 만든다.
        trading_days = {
            label
            for curve in symbol_curves.values()
            if isinstance(curve, dict)
            for label in curve
        }
        trading_day_curve = (
            {k: v for k, v in equity_curve.items() if k in trading_days}
            if trading_days
            else equity_curve
        )

        # Fill-event fees are the actual ledger charges, including sell taxes.
        events_path = lean_run.output_dir / "Algorithm-order-events.json"
        order_events = json.loads(events_path.read_text()) if events_path.is_file() else []
        bar_epochs = [shared_metrics._curve_key_epoch(key) for key in equity_curve]
        trades = self._load_trades(result, order_events, interval=request.interval, market=market, bar_epochs=bar_epochs)
        payload = {
            "engine": "lean",
            "run_id": lean_run.project.run_id,
            "strategy_id": request.strategy_id or "custom_yaml",
            "input_settings": request.model_dump(exclude={"access_token", "mode"}),
            "strategy_name": strategy_name,
            "start_date": request.start_date,
            "end_date": request.end_date,
            "interval": request.interval,
            "assumptions": build_backtest_assumptions(request, market, costs),
            "initial_capital": request.initial_capital,
            "final_capital": end_equity,
            "net_profit": net_profit,
            "net_profit_percent": net_profit_percent,
            "metrics": {
                "basic": {
                    "total_return": net_profit_percent,
                    "annual_return": parse_lean_value(
                        stats.get("Compounding Annual Return", 0)
                    ),
                    "max_drawdown": abs(parse_lean_value(stats.get("Drawdown", 0))),
                    "start_equity": start_equity,
                    "end_equity": end_equity,
                },
                "risk": {
                    "sharpe_ratio": parse_lean_value(stats.get("Sharpe Ratio", 0)),
                    "sortino_ratio": parse_lean_value(stats.get("Sortino Ratio", 0)),
                    "calmar_ratio": parse_lean_value(stats.get("Calmar Ratio", 0)),
                    "probabilistic_sharpe": parse_lean_value(
                        stats.get("Probabilistic Sharpe Ratio", 0)
                    ),
                },
                "greeks": {
                    "alpha": parse_lean_value(stats.get("Alpha", 0)),
                    "beta": parse_lean_value(stats.get("Beta", 0)),
                },
                "volatility": {
                    "annual_std_dev": parse_lean_value(
                        stats.get("Annual Standard Deviation", 0)
                    ),
                    "annual_variance": parse_lean_value(
                        stats.get("Annual Variance", 0)
                    ),
                },
                "benchmark": {
                    "information_ratio": parse_lean_value(
                        stats.get("Information Ratio", 0)
                    ),
                    "tracking_error": parse_lean_value(stats.get("Tracking Error", 0)),
                    "treynor_ratio": parse_lean_value(stats.get("Treynor Ratio", 0)),
                },
                "trading": {
                    "total_orders": int(parse_lean_value(stats.get("Total Orders", 0))),
                    "win_rate": parse_lean_value(stats.get("Win Rate", 0)),
                    "loss_rate": parse_lean_value(stats.get("Loss Rate", 0)),
                    "avg_win": parse_lean_value(stats.get("Average Win", 0)),
                    "avg_loss": parse_lean_value(stats.get("Average Loss", 0)),
                    "profit_loss_ratio": parse_lean_value(
                        stats.get("Profit-Loss Ratio", 0)
                    ),
                    "profit_factor": parse_lean_value(
                        stats.get("Profit Factor", stats.get("Profit-Loss Ratio", 0))
                    ),
                    "expectancy": parse_lean_value(stats.get("Expectancy", 0)),
                },
                "other": {
                    "total_fees": parse_lean_value(stats.get("Total Fees", 0)),
                    "portfolio_turnover": parse_lean_value(
                        stats.get("Portfolio Turnover", 0)
                    ),
                    "estimated_capacity": parse_lean_value(
                        stats.get("Estimated Strategy Capacity", 0)
                    ),
                    "drawdown_recovery": parse_lean_value(
                        stats.get("Drawdown Recovery", 0)
                    ),
                },
                # 두 엔진이 **같은 정의**로 낸 지표. LEAN 자체 통계는 워밍업
                # 프리롤까지 포함한 기간으로 계산돼 연율화가 왜곡되고(113.98% →
                # 60.40%), 연율화 기준도 Rust 와 다르다. 곡선 하나로 양쪽에
                # 같은 함수를 적용해야 값이 비교 가능해진다.
                "shared": shared_metrics.compute(
                    trading_day_curve, request.initial_capital, request.interval,
                    market="us" if market == "us" else "krx",
                    venue=request.venue,
                    order_window=request.order_window,
                ),
            },
            "equity_curve": equity_curve,
            "symbol_curves": symbol_curves,
            "benchmark_curve": benchmark_curve,
            "benchmark": dict(result_benchmark) if benchmark_curve else None,
            "trades_count": len(trades),
            "trades": trades,
            **shared_metrics.compute_period_returns(
                trading_day_curve, request.initial_capital, "us" if market == "us" else "krx"
            ),
        }
        payload["metrics"]["trading"].update(shared_metrics.compute_holding_metrics(trades))
        if benchmark_curve and not is_daily_interval(request.interval):
            # LEAN 은 분봉 비교 지수를 모른다. Rust 와 같은 수식으로 직접 산출하고,
            # 겹치는 시각이 모자라면 곡선도 함께 비운다(곡선만 붙고 지표가 `-` 인 불일치 방지).
            derived = shared_metrics.compute_benchmark_metrics(
                trading_day_curve, benchmark_curve, request.initial_capital, request.interval,
                market="us" if market == "us" else "krx", venue=request.venue,
                order_window=request.order_window,
            )
            if derived is None:
                benchmark_curve = None
                payload["benchmark_curve"] = None
                payload["benchmark"] = None
            else:
                payload["metrics"]["greeks"] = derived["greeks"]
                payload["metrics"]["benchmark"] = derived["benchmark"]
        open_positions = self._load_open_positions(result, workspace, request, market, bar_epochs)
        if open_positions:
            payload["open_positions"] = open_positions
        if benchmark_curve is None:
            # 비교 곡선이 없으면(분봉 포함) 알파·베타 등은 계산 불가다. LEAN 의 0 은
            # 「벤치마크 0 고정」 위의 값이라 0.0 으로 꾸미지 않고 null 로 둔다.
            for group, keys in (("greeks", ("alpha", "beta")),
                                ("benchmark", ("information_ratio", "tracking_error", "treynor_ratio"))):
                payload["metrics"][group] = {key: None for key in keys}
        # 공통 정의 지표(shared — 봉 단위 곡선)로 **표면 지표를 덮어쓴다.**
        #
        # LEAN 자체 통계(basic/risk/volatility)는 워밍업 프리롤 포함 기간 +
        # 다운샘플 곡선으로 계산돼 왜곡본이다(5분봉 실측: sharpe −45.6 vs
        # 봉 단위 −12.4). UI·게이트웨이 등 모든 소비자가 basic/risk 를 읽으므로
        # 원천에서 바로잡아야 소비자 수만큼의 수정이 필요 없다. LEAN 원본은
        # `lean_native` 로 보존한다 — 숨기는 게 아니라 자리만 바꾼다.
        shared = payload["metrics"].get("shared") or {}
        if shared:
            payload["metrics"]["lean_native"] = {
                "basic": dict(payload["metrics"]["basic"]),
                "risk": dict(payload["metrics"]["risk"]),
                "volatility": dict(payload["metrics"]["volatility"]),
            }
            payload["metrics"]["basic"].update(shared.get("basic") or {})
            # probabilistic_sharpe 는 shared 에 없다 — LEAN 값 유지.
            for key, value in (shared.get("risk") or {}).items():
                payload["metrics"]["risk"][key] = value
            payload["metrics"]["volatility"].update(shared.get("volatility") or {})
            # Rust 와 같은 정의의 낙폭 회복(무낙폭 0, 미복구 None, 복구 봉 수)으로 덮는다.
            payload["metrics"]["other"].update(shared.get("other") or {})
            basic = shared.get("basic") or {}
            if "total_return" in basic:
                payload["net_profit_percent"] = basic["total_return"]
        return payload

    def _load_bar_equity_curve(
        self, lean_run, interval: str, signal_start: date | None, market: str = "krx"
    ) -> dict[str, float] | None:
        """알고리즘이 `/Results/bar_equity.json` 로 남긴 봉 단위 곡선.

        키는 UTC epoch 초(`self.UtcTime`)라 11월 US 폴백의 01:xx 두 번이 갈린다.
        옛 `"%Y%m%d %H:%M"` 현지 naive 문자열도 읽는다(폴백 모호 구간은 먼저 온 쪽).
        """
        try:
            backtests_dir = lean_run.project.project_dir / "backtests"
            path = backtests_dir / "bar_equity.json"
            if not path.exists():
                # 결과가 타임스탬프 하위 폴더로 떨어지는 배포도 있다.
                candidates = sorted(backtests_dir.glob("*/bar_equity.json"))
                if not candidates:
                    return None
                path = candidates[-1]
            points = json.loads(path.read_text(encoding="utf-8"))
        except Exception:
            return None
        daily = is_daily_interval(interval)
        clock = UTC if daily else market_zone(market)
        curve: dict[str, float] = {}
        for item in points:
            if not isinstance(item, list) or len(item) != 2:
                continue
            stamp, value = item
            try:
                if isinstance(stamp, (int, float)):
                    # 일봉 시계는 UTC 날짜가 정본(`_load_equity_curve` 와 같다).
                    day, key_source = datetime.fromtimestamp(stamp, clock), stamp
                else:
                    key_source = datetime.strptime(str(stamp), "%Y%m%d %H:%M")
                    day = key_source
                key = format_market_time_key(key_source, interval, market)
            except (ValueError, OSError, OverflowError):
                continue
            if signal_start is not None and day.date() < signal_start:
                continue
            curve[key] = float(value)
        return curve or None

    def _load_equity_curve(
        self,
        result: dict[str, Any],
        interval: str,
        signal_start: date | None = None,
        market: str = "krx",
    ) -> dict[str, float]:
        """LEAN equity 곡선. **워밍업 프리롤 구간은 잘라낸다.**

        프리롤 때문에 `SetStartDate` 가 요청 시작일보다 앞이라, 자르지 않으면
        거래가 없는 평평한 구간이 곡선 앞에 붙는다. 그 구간이 연율화·변동성
        분모에 들어가 성과 지표를 통째로 왜곡한다 — 실제로 `annual_return` 이
        113.98% 에서 60.40% 로 떨어졌다(수익은 그대로인데 기간만 길어져서).
        """
        charts = result.get("charts", {})
        strategy_equity = charts.get("Strategy Equity", {})
        series = strategy_equity.get("series", {})
        equity_series = series.get("Equity", {})
        values = equity_series.get("values", [])
        curve: dict[str, float] = {}
        daily = is_daily_interval(interval)
        clock = UTC if daily else market_zone(market)
        for point in values:
            if not isinstance(point, list) or len(point) < 2:
                continue
            try:
                # Daily-frame close clocks carry the canonical date in UTC.
                # Intraday chart keys use the same market clock as primary CSV.
                dt = datetime.fromtimestamp(point[0], tz=clock)
                label = format_market_time_key(point[0], interval, market)
            except (TypeError, ValueError, OSError):
                continue
            value = point[4] if len(point) > 4 else point[1]
            if signal_start is not None and dt.date() < signal_start:
                continue
            curve[label] = float(value)
        return curve

    def _load_benchmark_curve(
        self,
        csv_path: Path,
        start_date: str,
        end_date: str,
    ) -> dict[str, float] | None:
        if not csv_path.exists():
            return None
        prices = read_cached_daily_index(csv_path)
        if not prices:
            return None
        req_start = date.fromisoformat(start_date)
        req_end = date.fromisoformat(end_date)
        filtered = [item for item in prices if req_start <= item.time.date() <= req_end]
        if not filtered:
            return None
        if filtered[-1].time.date() < req_end - timedelta(days=14):
            return None
        base_price = filtered[0].close
        if base_price <= 0:
            return None
        curve: dict[str, float] = {}
        for bar in filtered:
            curve[bar.time.strftime("%Y-%m-%d")] = round(
                ((bar.close - base_price) / base_price) * 100, 4
            )
        return curve

    def _load_symbol_curves(
        self,
        *,
        workspace: JobWorkspace,
        market: str,
        symbols: list[str],
        interval: str,
        start_date: str,
        end_date: str,
        initial_capital: float,
    ) -> dict[str, dict[str, float]]:
        daily = is_daily_interval(interval)
        reader = read_cached_daily_equity if daily else read_cached_minute_equity
        base_dir = (
            workspace.data_dir
            / "equity"
            / ("krx" if market == "krx" else "usa")
            / ("daily" if daily else "minute")
        )
        req_start = date.fromisoformat(start_date)
        req_end = date.fromisoformat(end_date)
        curves: dict[str, dict[str, float]] = {}

        for symbol in symbols:
            path = base_dir / f"{symbol.lower()}.csv"
            bars = reader(path)
            if not bars:
                continue
            filtered = [bar for bar in bars if req_start <= bar.time.date() <= req_end]
            if not filtered:
                continue
            base_close = next(
                (float(bar.close) for bar in filtered if float(bar.close) > 0), 0.0
            )
            if base_close <= 0:
                continue
            curve: dict[str, float] = {}
            zone = market_zone(market)
            previous_epoch = None
            for bar in filtered:
                # 캐시 CSV 는 시장 현지 naive 시각이라 11월 US 폴백의 01:xx 두 번이
                # 같은 문자열이다. 시간순 파일에서 현지 시각이 되감기면 두 번째(fold=1).
                label_time = bar.time
                if not daily:
                    epoch = label_time.replace(tzinfo=zone).timestamp()
                    if previous_epoch is not None and epoch <= previous_epoch:
                        label_time = label_time.replace(fold=1)
                    previous_epoch = label_time.replace(tzinfo=zone).timestamp()
                label = format_market_time_key(label_time, interval, market)
                curve[label] = round(
                    float(initial_capital) * (float(bar.close) / base_close), 4
                )
            if curve:
                curves[symbol.upper()] = curve

        return curves

    def _load_trades(
        self,
        result: dict[str, Any],
        order_events: list[dict] | None = None,
        *,
        interval: str,
        market: str,
        bar_epochs: list[float] | None = None,
    ) -> list[dict[str, Any]]:
        orders = result.get("orders", {})
        if isinstance(orders, dict):
            records = list(orders.values())
        elif isinstance(orders, list):
            records = orders
        else:
            records = []
        trades: list[dict[str, Any]] = []
        for order in records:
            if not isinstance(order, dict):
                continue
            if order.get("status") != 3:
                continue
            symbol_payload = order.get("symbol", {})
            if isinstance(symbol_payload, dict):
                symbol_value = str(symbol_payload.get("value", ""))
            else:
                symbol_value = str(symbol_payload)
            direction = "Buy" if int(order.get("direction", 0)) == 0 else "Sell"
            fees = [event for event in (order_events or [])
                    if event.get("orderId") == order.get("id") and event.get("status") in ("filled", "partiallyFilled")]
            closed = [trade for trade in result.get("totalPerformance", {}).get("closedTrades", [])
                      if order.get("id") in trade.get("orderIds", [])
                      and trade.get("exitTime") == order.get("lastFillTime", order.get("time"))]
            holding = LeanBacktestService._closed_holding(closed, order, interval, market, bar_epochs) if closed and direction == "Sell" else {}
            trades.append(
                {
                    **holding,
                    **({"fee": sum(float(e.get("orderFeeAmount", 0)) for e in fees)} if fees else {}),
                    **({"profit": sum(float(t["profitLoss"]) - float(t.get("totalFees", 0)) for t in closed)} if closed else {}),
                    "symbol": symbol_value.upper(),
                    "direction": direction,
                    "quantity": abs(int(float(order.get("quantity", 0) or 0))),
                    "price": float(order.get("price", 0) or 0),
                    "time": format_market_time_key(_lean_order_epoch(order.get("time")), interval, market),
                }
            )
        return trades

    @staticmethod
    def _closed_holding(closed, order, interval: str, market: str, bar_epochs: list[float] | None) -> dict[str, Any]:
        """청산 거래의 진입 시각·보유 봉/일 수(최초 진입 기준). 진입 시각을 읽을 수 없으면 비운다."""
        try:
            entry_epoch = min(_lean_order_epoch(t["entryTime"]) for t in closed)
            exit_epoch = _lean_order_epoch(order.get("lastFillTime", order.get("time")))
        except (KeyError, TypeError, ValueError):
            return {}
        out: dict[str, Any] = {
            "entry_time": format_market_time_key(entry_epoch, interval, market),
            "holding_days": round(max(0.0, exit_epoch - entry_epoch) / 86400.0, 2),
        }
        bars = LeanBacktestService._bars_between(
            bar_epochs, format_market_time_key(entry_epoch, interval, market), format_market_time_key(exit_epoch, interval, market)
        )
        if bars is not None:
            out["holding_bars"] = bars
        return out

    @staticmethod
    def _bars_between(bar_epochs: list[float] | None, entry_key: str, exit_key: str) -> int | None:
        """진입 봉 이후 ~ 청산 봉까지의 곡선 봉 수. 곡선이 없으면 None."""
        if not bar_epochs:
            return None
        entry, exit_ = shared_metrics._curve_key_epoch(entry_key), shared_metrics._curve_key_epoch(exit_key)
        return sum(1 for epoch in bar_epochs if entry < epoch <= exit_)

    def _load_open_positions(
        self, result: dict[str, Any], workspace: JobWorkspace, request: BacktestRunRequest,
        market: str, bar_epochs: list[float] | None,
    ) -> list[dict[str, Any]]:
        """백테스트 종료 시점에 남은 보유 포지션. 체결 주문을 시간순으로 되짚고 마지막 종가로 평가한다."""
        orders = result.get("orders", {})
        records = list(orders.values()) if isinstance(orders, dict) else list(orders) if isinstance(orders, list) else []
        filled = []
        for order in records:
            if isinstance(order, dict) and order.get("status") == 3:
                try:
                    filled.append((_lean_order_epoch(order.get("lastFillTime", order.get("time"))), order))
                except (TypeError, ValueError):
                    continue
        filled.sort(key=lambda item: item[0])
        held: dict[str, dict[str, float]] = {}
        for epoch, order in filled:
            payload = order.get("symbol", {})
            symbol = str(payload.get("value", "") if isinstance(payload, dict) else payload).upper()
            quantity = abs(int(float(order.get("quantity", 0) or 0)))
            price = float(order.get("price", 0) or 0)
            if not symbol or quantity <= 0:
                continue
            slot = held.setdefault(symbol, {"qty": 0.0, "cost": 0.0, "entry": 0.0})
            if int(order.get("direction", 0)) == 0:
                if slot["qty"] <= 0:
                    slot["entry"] = epoch
                slot["qty"] += quantity
                slot["cost"] += quantity * price
            else:
                average = slot["cost"] / slot["qty"] if slot["qty"] > 0 else 0.0
                sold = min(quantity, slot["qty"])
                slot["qty"] -= sold
                slot["cost"] -= average * sold
        daily = is_daily_interval(request.interval)
        reader = read_cached_daily_equity if daily else read_cached_minute_equity
        base_dir = workspace.data_dir / "equity" / ("krx" if market == "krx" else "usa") / ("daily" if daily else "minute")
        req_start, req_end = date.fromisoformat(request.start_date), date.fromisoformat(request.end_date)
        positions: list[dict[str, Any]] = []
        for symbol, slot in sorted(held.items()):
            if slot["qty"] <= 0:
                continue
            bars = [bar for bar in reader(base_dir / f"{symbol.lower()}.csv") if req_start <= bar.time.date() <= req_end]
            mark = next((float(bar.close) for bar in reversed(bars) if float(bar.close) > 0), 0.0)
            if mark <= 0:
                continue  # 종가를 알 수 없으면 평가액을 꾸며 내지 않는다.
            quantity = int(slot["qty"])
            avg_price = slot["cost"] / slot["qty"]
            last_epoch = max((e for e in (bar_epochs or [])), default=slot["entry"])
            entry_key = format_market_time_key(slot["entry"], request.interval, market)
            end_key = format_market_time_key(max(last_epoch, slot["entry"]), request.interval, market)
            unrealized = (mark - avg_price) * quantity
            positions.append({
                "symbol": symbol,
                "quantity": quantity,
                "avg_entry_price": round(avg_price, 4),
                "mark_price": round(mark, 4),
                "market_value": round(mark * quantity, 2),
                "unrealized_pnl": round(unrealized, 2),
                "unrealized_pnl_pct": round((mark / avg_price - 1.0) * 100.0, 2) if avg_price > 0 else 0.0,
                "entry_time": entry_key,
                "holding_bars": self._bars_between(bar_epochs, entry_key, end_key) or 0,
                "holding_days": round(max(0.0, max(last_epoch, slot["entry"]) - slot["entry"]) / 86400.0, 2),
            })
        return positions

    def _job_workspace_root(self, job_id: str) -> Path:
        return self.workspace_root / "jobs" / job_id
