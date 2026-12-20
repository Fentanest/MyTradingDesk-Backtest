"""Lean Code Generator - Schema Based.

StrategySchema → Lean Python 코드 변환.
"""

from __future__ import annotations

import logging
import math
import re
import textwrap
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Any, Dict, List, Optional, Union

from kis_backtest.benchmark import result_benchmark_by_id
from kis_backtest.codegen.session import FIELDS as SESSION_FIELDS
from kis_backtest.codegen.session import session_helper, us_bar_start_lines
from kis_backtest.codegen.validator import IndicatorValidator
from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY
from kis_backtest.core.converters import from_definition
from kis_backtest.core.indicator import INDICATOR_REGISTRY, get_indicator_info
from kis_backtest.core.schema import (
    PRICE_FIELDS,
    CandlestickSchema,
    CompositeConditionSchema,
    ConditionSchema,
    IndicatorSchema,
    OperatorType,
    StrategySchema,
)
from kis_backtest.core.strategy import StrategyDefinition
from kis_backtest.strategies.base import BaseStrategy

from .candlestick_helpers import DIRECTIONAL_SOURCE, PROJECT_CLASSES, PROJECT_SOURCE
from .execution import FILL_SOURCE, PROFILES
from .krx_ticks import TICK_SOURCE

logger = logging.getLogger(__name__)


# Primary subscription format inputs; auxiliary visibility remains separate below.
EQUITY_DATA_CLASSES = {
    "krx": ("KRXEquity", "krx"),
    "us": ("USEquity", "usa"),
}

EQUITY_SERIES_PATTERNS = {
    "krx": r"[0-9]{6}",
    "us": r"[A-Za-z][A-Za-z0-9]*(?:[.-][A-Za-z0-9]+)*",
}


def is_equity_series_target(target: str, market: str) -> bool:
    pattern = EQUITY_SERIES_PATTERNS.get(market)
    return pattern is not None and re.fullmatch(pattern, target) is not None


def emit_equity_data_class(class_name: str, store_market: str, daily: bool) -> str:
    """Emit the shared primary CSV reader; stored labels are already visible."""
    frequency, timestamp_format = (
        ("daily", "%Y%m%d") if daily else ("minute", "%Y%m%d %H:%M")
    )
    source = 'f"/Data/equity/' + store_market + '/' + frequency + '/{symbol}.csv"'
    parser = f'datetime.strptime(cols[0], "{timestamp_format}")'
    # The workspace carries calculation instants; accept dated fixture/legacy rows.
    end_time = '\n            data.EndTime = data.Time'
    if daily:
        parser = f'datetime.strptime(cols[0], "%Y%m%d %H:%M:%S") if " " in cols[0] else {parser}'
    return f'''
class {class_name}(PythonData):
    """주식 커스텀 데이터"""

    def GetSource(self, config, date, isLive):
        symbol = config.Symbol.Value.lower()
        source = {source}
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None

        data = {class_name}()
        data.Symbol = config.Symbol

        try:
            cols = line.split(",")
            data.Time = {parser}{end_time}
            data.Value = float(cols[4])
            data["Open"] = float(cols[1])
            data["High"] = float(cols[2])
            data["Low"] = float(cols[3])
            data["Close"] = float(cols[4])
            data["Volume"] = float(cols[5])
        except Exception:
            return None

        return data'''


# LEAN 지표 객체가 아니라 **생성 코드 안에서 직접 계산**되는 지표들.
# `.Update()` 루프에서 빼야 하고(정수·부동소수 카운터라 Update 가 없다),
# 값도 `self.indicators[...]` 에 담긴 원시값을 그대로 읽는다.
CUSTOM_INDICATOR_IDS = {
    "beta",
    "alpha",
    "consecutive",
    "disparity",
    "volatility_ind",
    "change",
    "volume_sma",
    "volume_ema",
    "turnover",
    "volume_ratio",
    "volume_spike",
    "ema_distance_pct",
    "range_compression",
    "lower_high_count",
    "higher_low_count",
    "opening_range",
    "time_window_guard",
    "rsi_regime",
    "macd_divergence",
    "rsi_divergence",
    "stochastic_divergence",
    "atr_trailing_stop",
    "adaptive_exit",
    "supercycle_regime",
    "higher_tf_ema",
    "higher_tf_rsi_regime",
    "returns",
    "highest_high",
    "lowest_low",
    "high_pullback_level",
    "low_rebound_level",
    "high_breakout_level",
    "recent_extrema_band",
    "ma_gap_pct",
    "price_source",
    "foreign_net_buy",
    "inst_net_buy",
    "retail_net_buy",
}

# dict 값을 저장하는 커스텀 지표 → 기본 출력 키. `value`/생략 출력은 이 키로 읽는다.
DICT_CUSTOM_INDICATOR_IDS = {
    "opening_range": "high",
    "time_window_guard": "allow_entry",
    "rsi_regime": "bull",
    "macd_divergence": "bull",
    "rsi_divergence": "bull",
    "stochastic_divergence": "bull",
    "adaptive_exit": "trail_level",
    "supercycle_regime": "active",
    "higher_tf_rsi_regime": "bull",
    "recent_extrema_band": "high_trigger",
    "ma_gap_pct": "gap_pct",
    "price_source": "close",
    "foreign_net_buy": "value",
    "inst_net_buy": "value",
    "retail_net_buy": "value",
}
CUSTOM_OUTPUT_ALIASES = {
    "price_source": {"price": "close"},
}


# Buffered formulas that consume only their own completed OHLCV axis.
AUX_CUSTOM_SUPPORTED = {
    'beta', 'alpha', 'consecutive', 'volume_sma', 'volume_ratio', 'volume_spike',
    'range_compression', 'lower_high_count', 'higher_low_count',
    'highest_high', 'lowest_low', 'high_pullback_level', 'low_rebound_level',
    'high_breakout_level', 'recent_extrema_band', 'ma_gap_pct', 'price_source',
}
AUX_CUSTOM_REJECTIONS = {
    key: ('primary automatic LEAN helper subscription/readiness is not source scoped'
          if key in {'disparity', 'returns', 'rsi_regime', 'macd_divergence', 'rsi_divergence',
                     'adaptive_exit', 'supercycle_regime', 'higher_tf_rsi_regime'}
          else 'source timestamp/session or formula readiness parity is unresolved')
    for key in CUSTOM_INDICATOR_IDS - AUX_CUSTOM_SUPPORTED
}
AUX_CUSTOM_REJECTIONS['ema_distance_pct'] = 'rolling-window EMA differs from Rust recursive full-history EMA'


# 분봉 주 구독 위에 얹는 **일봉 계열의 가시성 지연**.
# 일봉 D 는 D 일 장중에는 아직 확정되지 않았으므로 D+1 세션부터 보여야 한다.
# CSV 의 날짜(00:00)에 16시간을 더하면 장 마감(15:30) 뒤·다음 09:00 앞에
# 놓인다. Rust `series_loader::DAILY_VISIBILITY_SHIFT_SECS` 와 같은 값이다.
DAILY_VISIBILITY_SHIFT_EXPR = " + timedelta(hours=16)"


@dataclass
class CodeGenConfig:
    """코드 생성 설정"""
    market: str = "krx"  # krx, us
    session: str | None = None  # Selected input axis; defaults to J/regular.
    interval: str = "1d"  # 1m, 3m, 5m, 10m, 15m, 30m, 60m, 120m, 240m, 1d, 1w, 1mo, 1y
    benchmark_symbol: Optional[str] = None
    # beta/alpha의 `auto`를 해석하는 국내 종목 시장 원장. 서비스는
    # `${DATA_ROOT}/shared/catalog/kr/symbols.json`에서 읽어 전달하며, 없으면 추측하지 않는다.
    symbol_markets: Optional[Dict[str, str]] = None
    krx_instruments: dict[str, dict] | None = None
    currency: str = ""
    commission_rate: float = 0.00015  # 0.015%
    tax_rate: float = 0.002  # 0.2% (KRX 매도세) — sell_tax_schedule 에 없는 종목에만
    # 종목별 수수료·매도세 체결일 기간표(국장). 서비스가 비용 기본표
    # (lean_backend/costs.py)로 해석해 넣는다. Rust `ResolvedCosts` 와 같다.
    commission_rates: dict[str, float] | None = None
    sell_tax_schedule: dict[str, list[dict]] | None = None
    us_sell_fees: dict | None = None
    slippage: float = 0.0  # 슬리피지 (기본 0%)
    initial_capital: float = 100_000_000  # 1억원
    # 워밍업 프리롤 시작일(YYYY-MM-DD). 지정하면 `SetStartDate` 는 이 날짜가
    # 되고, 사용자가 요청한 시작일 이전에는 **주문만 막는다**.
    #
    # `SetWarmUp` 은 커스텀 데이터(PythonData)에서 봉을 기대만큼 세지 못해
    # 프리롤 데이터를 실어도 지표가 구간 안에서야 익었다. 데이터를 통째로
    # 백테스트 구간에 넣고 주문을 게이트하면 Rust 와 같은 방식이 되어
    # 지표가 요청 첫날부터 완전히 익어 있다.
    data_start_date: Optional[str] = None


def resolve_runtime_benchmark_targets(
    schema: StrategySchema,
    config: CodeGenConfig,
    symbols: List[str],
) -> Dict[tuple[str, str], str]:
    """(종목, indicator alias) → 승인된 실제 benchmark target.

    Rust `resolve_runtime_benchmark_target`과 같은 시장군 계약이다. NDX와 교차
    시장 override는 명시적으로 거절하며, 국내 auto는 종목 마스터 없이
    KOSPI라고 추측하지 않는다.
    """
    resolved: Dict[tuple[str, str], str] = {}
    benchmark_indicators = [
        indicator for indicator in schema.get_unique_indicators()
        if indicator.id in {"beta", "alpha"}
    ]
    if not benchmark_indicators:
        return resolved

    market = (config.market or "").strip().lower()
    symbol_markets = {
        str(symbol).strip().upper(): str(value).strip().upper()
        for symbol, value in (config.symbol_markets or {}).items()
    }
    for symbol_raw in symbols:
        symbol = symbol_raw.strip().upper()
        if market == "us":
            symbol_market = "US"
        elif market == "krx":
            symbol_market = symbol_markets.get(symbol, "")
            if symbol_market not in {"KOSPI", "KOSDAQ"}:
                raise ValueError(
                    f"SERIES_INPUT_UNAVAILABLE: {symbol}의 KOSPI/KOSDAQ 시장을 symbols.json에서 확인할 수 없어 "
                    "benchmark_target=auto를 해석할 수 없습니다"
                )
        else:
            raise ValueError(f"시장 대비 민감도(beta/alpha)를 계산할 수 없는 시장입니다: {config.market}")

        for indicator in benchmark_indicators:
            alias = indicator.alias or indicator.id
            requested = (indicator.benchmark_target or "auto").strip().lower() or "auto"
            if symbol_market == "US":
                mapping = {"auto": "spx", "spx": "spx", "comp": "comp", "dji": "dji"}
            elif symbol_market == "KOSPI":
                mapping = {"auto": "kospi", "kospi": "kospi", "kospi200": "kospi200"}
            else:
                mapping = {"auto": "kosdaq", "kosdaq": "kosdaq"}
            target = mapping.get(requested)
            if target is None:
                raise ValueError(
                    f"SERIES_TARGET_UNSUPPORTED: indicators.benchmark_target: {symbol_market} 종목에 benchmark_target={requested}를 사용할 수 없습니다"
                )
            resolved[(symbol, alias)] = target
    return resolved


def collect_series_refs(schema) -> list[tuple[str, str]]:
    """전략이 참조하는 (계열 대상, 주기) 조합.

    `series_target: kospi` + `series_timeframe: 1d` 처럼 **대상 종목이나 주기가
    기본 구독과 다른** 조건을 찾는다. 코드젠은 이걸로 consolidator 를 만들고,
    데이터 준비는 이걸로 어떤 CSV 를 워크스페이스에 실을지 정한다 —
    **둘이 같은 함수를 봐야** 코드와 데이터가 어긋나지 않는다.

    반환은 정렬된 목록이라 코드 생성이 결정적이다.
    """
    refs: set[tuple[str, str]] = set()

    def walk(cond) -> None:
        if isinstance(cond, CompositeConditionSchema):
            for sub in cond.conditions:
                walk(sub)
        elif isinstance(cond, ConditionSchema):
            target = (cond.series_target or "self").strip() or "self"
            timeframe = (cond.series_timeframe or "context").strip()
            if timeframe:
                refs.add((target, timeframe))

    for root in (getattr(schema, "entry", None), getattr(schema, "exit", None),
                 getattr(schema, "trading", None)):
        if root is not None:
            walk(root)
    return sorted(refs)


def collect_series_references(schema):
    """Reference kinds are per condition; forming does not require an upper file."""
    refs = {}
    def walk(cond):
        if isinstance(cond, CompositeConditionSchema):
            for sub in cond.conditions:
                walk(sub)
        elif isinstance(cond, ConditionSchema) and not cond.is_empty:
            ref = (cond.series_target or 'self', cond.series_timeframe or 'context')
            refs.setdefault(ref, set()).add(cond.candle_reference or 'last_closed')
    for root in (schema.entry, schema.exit, getattr(schema, 'trading', None)):
        if root is not None:
            walk(root)
    return refs


# 비교 지수의 사용자 이름(오류 안내용).
COMPARE_INDEX_NAMES = {
    "kospi": "코스피", "kosdaq": "코스닥", "kospi200": "코스피200",
    "spx": "S&P 500", "comp": "나스닥 종합", "dji": "다우존스 산업평균",
}


def collect_indicator_series(schema) -> dict[str, tuple[str, str]]:
    """지표 alias → (계열 대상, 주기).

    같은 전략 안에서도 지표마다 보는 계열이 다르다 — `kospi_ma` 는 코스피
    **일봉**으로, `ma15` 는 자기 종목 **15분봉**으로 갱신해야 한다. 조건이
    지표를 참조할 때 그 조건의 `series_target`/`series_timeframe` 이 곧 그
    지표의 계열이다.

    한 alias 가 서로 다른 계열로 참조되면 표현할 수 없으므로 예외를 낸다 —
    조용히 하나를 고르면 나머지 조건이 엉뚱한 봉으로 평가된다.
    """
    mapping: dict[str, tuple[str, str]] = {}
    conflicts: set[str] = set()

    def bind(alias: object, series: tuple[str, str]) -> None:
        if not isinstance(alias, str) or not alias or alias in PRICE_FIELDS:
            return
        existing = mapping.get(alias)
        if existing is None:
            mapping[alias] = series
        elif existing != series:
            conflicts.add(alias)

    def walk(cond) -> None:
        if isinstance(cond, CompositeConditionSchema):
            for sub in cond.conditions:
                walk(sub)
        elif isinstance(cond, ConditionSchema):
            if not cond.series_timeframe and not cond.series_target and not cond.candlestick:
                return
            timeframe = (cond.series_timeframe or "context").strip()
            series = ((cond.series_target or "self").strip() or "self", timeframe)
            bind(cond.indicator, series)
            bind(cond.compare_to, series)
            bind(cond.candlestick, series)

    for root in (getattr(schema, "entry", None), getattr(schema, "exit", None),
                 getattr(schema, "trading", None)):
        if root is not None:
            walk(root)

    if conflicts:
        # 사용자 안내 문장(원문 그대로 화면에 나간다): 내부 계열 표기·지표 별칭은 넣지 않는다.
        raise ValueError(
            "같은 지표가 서로 다른 종목 또는 주기의 조건에 사용됐습니다. "
            "대상과 주기마다 지표를 따로 추가해 주세요."
        )
    return mapping


# indicator_map.rs 의 기간 기본값과 같다(기간을 생략한 지표도 같은 값으로 판정한다).
_DAILY_MA_DEFAULT_PERIOD = {'kama': 10, 't3': 10, 'alma': 9, 'wma': 14, 'vidya': 14, 'frama': 16}


def validate_daily_moving_average_periods(schema, base_timeframe, available_bars=None):
    """Daily moving averages: period must be a positive integer.

    No fixed upper bound: LEAN warm-up is computed from the period.
    `available_bars` ((target, timeframe) -> 실제 확보한 확정 봉 수)가 주어지면
    기간이 확보 봉 수를 넘는 지표를 거절한다. 달력 기대값은 쓰지 않는다."""
    moving_averages = {'sma', 'ema', 'dema', 'tema', 'hma', 'kama', 'alma',
                       'lwma', 'trima', 't3', 'zlema', 'wma', 'frama', 'vidya'}
    series = collect_indicator_series(schema)
    for indicator in schema.indicators:
        target, timeframe = series.get(indicator.alias, ('self', 'context'))
        if timeframe == 'context':
            timeframe = base_timeframe
        period = indicator.params.get('period', _DAILY_MA_DEFAULT_PERIOD.get(indicator.id, 20))
        if indicator.id not in moving_averages or timeframe != '1d':
            continue
        if (isinstance(period, bool) or not isinstance(period, (int, float))
                or not math.isfinite(period) or period < 1 or float(period) != int(period)):
            raise ValueError(f'INVALID_MA_PERIOD: strategy.indicators[{indicator.alias}].params.period: {period} must be an integer >= 1')
        if available_bars is None:
            continue
        label = indicator.name or indicator.alias or indicator.id
        count = available_bars.get(((target or 'self').lower(), '1d'))
        if count is None:
            raise ValueError(f'{label}: 확보 봉 수 미확인')
        if period > count:
            raise ValueError(f'DAILY_MA_PERIOD_EXCEEDED: {label}: 봉 부족(확보 {count}봉)')


class LeanCodeGenerator:
    """Lean 코드 생성기 - Schema Based
    
    StrategySchema를 읽어 Lean Python 알고리즘 코드를 생성합니다.
    
    Example:
        # StrategySchema 직접 사용
        schema = StrategySchema(...)
        generator = LeanCodeGenerator(schema)
        
        # StrategyDefinition도 자동 변환
        definition = StrategyRegistry.build("rsi_oversold")
        generator = LeanCodeGenerator(definition)
        
        code = generator.generate(
            symbols=["005930", "000660"],
            start_date="2024-01-01",
            end_date="2024-12-31",
        )
    """
    
    def __init__(
        self,
        strategy: Union[StrategySchema, StrategyDefinition, BaseStrategy],
        config: Optional[CodeGenConfig] = None,
    ):
        if strategy is None:
            raise ValueError("strategy cannot be None")

        # BaseStrategy 인스턴스 저장 (커스텀 로직용)
        self._base_strategy: Optional[BaseStrategy] = None

        # BaseStrategy → StrategyDefinition → StrategySchema
        if isinstance(strategy, BaseStrategy):
            self._base_strategy = strategy
            definition = strategy.build()
            self.schema = from_definition(definition)
            self._original_definition = definition
        # StrategyDefinition → StrategySchema 자동 변환
        elif isinstance(strategy, StrategyDefinition):
            self.schema = from_definition(strategy)
            self._original_definition = strategy
        else:
            self.schema = strategy
            self._original_definition = None

        if self.schema is None:
            raise ValueError("Failed to create strategy schema")

        self.config = config or CodeGenConfig()
        validate_daily_moving_average_periods(self.schema, self.config.interval)
        self._benchmark_targets: Dict[tuple[str, str], str] = {}
        self._benchmark_defs: set[str] = set()
        # 다종목 LEAN 은 종목별 가상 현금 슬리브로 Rust `equal_static` 과 맞춘다.
        self._multi_symbol = False
        self._offset_history_alias: Dict[str, str] = {}

        # 지표 맵 구축 (alias → IndicatorSchema)
        self._indicator_map = self.schema.collect_all_indicators()

        # 캔들스틱 맵 구축 (alias → CandlestickSchema)
        self._candlestick_map: Dict[str, CandlestickSchema] = {
            cs.alias or cs.id: cs for cs in self.schema.candlesticks
        }

        # 고유 지표 목록 (중복 제거)
        self._unique_indicators = self.schema.get_unique_indicators()

        # sanitization collision 감지: 서로 다른 alias가 같은 Python 식별자로 충돌할 경우 suffix 부여
        self._sanitized_alias_map: Dict[str, str] = self._build_sanitized_alias_map()

        self._unique_indicators = self._order_indicators_by_source(self._unique_indicators)
        self._validate_indicators()

        # 다시계열 배선 — 어떤 지표/가격을 어느 계열 봉으로 갱신할지.
        self._series_defs, self._alias_series = self._resolve_series()
        self._validate_source_series()

        # offset 조건(N봉 전 참조)이 쓰는 값과 되짚기 깊이.
        self._offset_history, self._offset_depth = self._collect_offset_history()

    # ------------------------------------------------------------------
    # 다시계열(multi-timeframe)
    # ------------------------------------------------------------------

    @staticmethod
    def _normalize_tf(timeframe: str) -> str:
        tf = (timeframe or "").strip().lower()
        return {"d": "1d", "day": "1d", "daily": "1d", "w": "1w", "mo": "1mo", "y": "1y"}.get(tf, tf)

    def _effective_tf(self, timeframe: str) -> str:
        return self._normalize_tf(self.config.interval if timeframe == "context" else timeframe)

    @staticmethod
    def _series_key(target: str, timeframe: str) -> str:
        """계열 식별자. 생성 코드의 dict 키이자 변수 접미사로 쓴다."""
        return LeanCodeGenerator._sanitize_var_name(f"{target}_{timeframe}")

    def _resolve_series(self) -> tuple[dict, dict]:
        """(계열키 → 계열정의, 지표alias → 계열키) 를 만든다.

        기본 구독과 같은 계열(`self` + 요청 주기)은 **계열로 치지 않는다** —
        기존 경로 그대로 주 봉에서 갱신되므로 여기 담으면 이중 갱신이 된다.

        보조 계열은 **일봉 프레임만** 받는다. 데이터 준비(`_prepare_krx_data`)가
        거래소 공식 일봉만 별도 계열로 싣기 때문이고, 여기서 조용히 통과시키면
        코드는 그 계열을 읽는데 CSV 가 없어 조건이 영영 거짓이 된다.
        """
        primary = ("self", self._normalize_tf(self.config.interval))
        defs: dict[str, dict] = {}
        alias_series: dict[str, str] = {}

        for target, timeframe in collect_series_refs(self.schema):
            tf = self._effective_tf(timeframe)
            if target not in {'self', 'kospi', 'kosdaq', 'kospi200', 'spx', 'comp', 'dji'} and not is_equity_series_target(target, self.config.market):
                raise ValueError(f"SERIES_TARGET_UNSUPPORTED: series_target={target}")
            if (target, tf) == primary:
                continue
            is_daily_frame = tf in {"1d", "1w", "1mo", "1y"}
            is_minute_frame = bool(re.fullmatch(r"\d+m", tf))
            if target == "self":
                if not (is_daily_frame or is_minute_frame):
                    raise ValueError(
                        f"보조 계열 주기를 해석할 수 없습니다: {target} {timeframe}"
                    )
                if is_minute_frame and primary[1] in {"1d", "1w", "1mo", "1y"}:
                    # 일봉 주 구독 + 분봉 보조는 시간 규약이 섞인다 — 일봉 ts 는
                    # 날짜 표현(자정), 분봉 ts 는 절대 시각이라 정렬이 성립하지
                    # 않는다. Rust 도 이 조합의 가시성을 정의하지 않는다.
                    raise ValueError(
                        "일봉 이상으로 실행할 때는 분봉 조건을 함께 사용할 수 없습니다. "
                        "조건 주기를 일봉 이상으로 바꾸거나 실행 주기를 분봉으로 바꿔 주세요."
                    )
            else:
                # 지수는 일봉만 수집한다. 분봉 지수를 조용히 통과시키면 CSV 가
                # 없어 조건이 영영 거짓이 된다.
                if not is_daily_frame:
                    if target in COMPARE_INDEX_NAMES:
                        raise ValueError(
                            f"지수 비교 조건({COMPARE_INDEX_NAMES[target]})은 일·주·월·년봉만 사용할 수 있습니다. "
                            "지수 비교 조건을 일·주·월·년봉으로 바꿔 주세요."
                        )
                    raise ValueError(
                        f"다른 종목 비교 조건({target})은 일·주·월·년봉만 사용할 수 있습니다. "
                        "비교 조건을 일·주·월·년봉으로 바꿔 주세요."
                    )
            defs[self._series_key(target, tf)] = {"target": target, "timeframe": tf}

        for alias, (target, timeframe) in collect_indicator_series(self.schema).items():
            tf = self._effective_tf(timeframe)
            if (target, tf) == primary:
                continue
            key = self._series_key(target, tf)
            if key not in defs:
                continue
            indicator = self._indicator_map.get(alias)
            if indicator and indicator.id in AUX_CUSTOM_REJECTIONS:
                raise ValueError(f"INDICATOR_UNSUPPORTED: {alias}({indicator.id}): "
                                 + AUX_CUSTOM_REJECTIONS[indicator.id])
            alias_series[alias] = key

        return defs, alias_series

    def _condition_series_key(self, cond) -> Optional[str]:
        """조건이 보는 계열의 키. 기본 구독이면 None."""
        timeframe = self._effective_tf(getattr(cond, "series_timeframe", None) or "context")
        if not timeframe:
            return None
        target = (getattr(cond, "series_target", None) or "self").strip() or "self"
        key = self._series_key(target, timeframe)
        if key not in self._series_defs:
            return None
        return key

    # ------------------------------------------------------------------
    # 봉 기준(candle_reference / candle_offset_bars)
    # ------------------------------------------------------------------

    @staticmethod
    def _condition_offset(cond) -> int:
        """조건을 **몇 봉 전** 값으로 평가할지. 0 이면 현재 봉.

        Rust `graph_runtime::interpreter::condition_cursor_index` 와 같은 규칙:

          * `closed_offset` — `candle_offset_bars` 만큼 뒤로. **최소 1**이다
            (0 이나 누락은 1로 본다).
          * `forming` / `last_closed` / 없음 — 현재 봉.

        forming 값은 별도 C2 경로가 선택한다. offset은 closed에만 적용한다.
        """
        reference = (getattr(cond, "candle_reference", None) or "").strip().lower()
        if reference != "closed_offset":
            return 0
        raw = getattr(cond, "candle_offset_bars", None)
        try:
            offset = int(raw)
        except (TypeError, ValueError):
            offset = 1
        return max(1, offset)

    def _collect_offset_history(self) -> tuple[dict, int]:
        """(계열키 → {변수명: 읽기코드}, 최대 되짚기 깊이).

        offset 조건이 쓰는 변수만 이력을 남긴다. offset 을 안 쓰는 전략에는
        코드가 한 줄도 안 붙으므로 기존 경로에 영향이 없다.

        계열키는 그 변수를 **어느 블록에서 갱신할지** 정한다. 보조 계열 지표의
        이력을 주 봉 블록에서 쌓으면 15분마다 한 칸씩 밀려 "3일 전 일봉"이
        실제로는 45분 전 값이 된다.
        """
        scopes: dict[Optional[str], dict[str, str]] = {}
        depth = 0

        def walk(cond) -> None:
            nonlocal depth
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    walk(sub)
                return
            if not isinstance(cond, ConditionSchema):
                return
            offset = self._condition_offset(cond)
            if offset <= 0:
                return
            # 교차(cross)는 커서보다 한 봉 더 앞을 본다.
            needed = offset + (1 if cond.operator in (OperatorType.CROSS_ABOVE, OperatorType.CROSS_BELOW) else 0)
            key = self._condition_series_key(cond)
            depth = max(depth, needed + int(key is not None))
            bucket = scopes.setdefault(key, {})
            if cond.is_candlestick_condition():
                alias = cond.candlestick
                bucket[f"{alias}_signal"] = f"self.candlesticks[symbol]['{alias}'].Current.Value"
                return
            for alias, output in (
                (cond.indicator, cond.indicator_output or "value"),
                (cond.compare_to, cond.compare_output or "value"),
            ):
                if alias is None:
                    continue
                code, var = self._get_indicator_code(alias, output, key)
                bucket[var] = code
                if key is None and alias not in PRICE_FIELDS and alias != "price" and not alias.startswith("session."):
                    self._offset_history_alias[var] = alias

        for root in (self.schema.entry, self.schema.exit, getattr(self.schema, "trading", None)):
            if root is not None:
                walk(root)
        return scopes, depth

    def _readiness_exclusions(self) -> list[str]:
        """전역 준비 확인에서 빼는 지표 — forming 계열과 macd_divergence 의 내부 선."""
        return sorted(self._forming_aliases() | {
            (ind.alias or ind.id) + '__macd_indicator' for ind in self._unique_indicators
            if ind.id == 'macd_divergence'
        })

    def _alias_ready_expr(self, alias: str) -> str:
        """한 지표(와 그 하위 지표)가 준비됐는지 — 준비 전 값으로 직전값·이력을 오염시키지 않는다.

        전역 `indicators_ready` 와 같은 제외 규칙을 쓴다(자기 준비 정의를 가진 지표)."""
        return (f"all(getattr(ind, 'IsReady', True) for key, ind in self.indicators[symbol].items() "
                f"if (key == {alias!r} or key.startswith({alias + '_'!r})) and not any("
                f"key == source or key.startswith(source + '_') for source in {self._readiness_exclusions()!r}))")

    def _generate_history_appends(self, series_key: Optional[str], indent: str) -> str:
        """해당 블록에서 남길 이력 append 줄."""
        bucket = self._offset_history.get(series_key) or {}
        if not bucket:
            return ""
        lines = [f"{indent}# offset 조건용 값 이력 (N봉 전 참조)"]
        for var, code in sorted(bucket.items()):
            if series_key is None and code.startswith("self.candlesticks["):
                continue  # primary patterns record before the readiness gate below
            alias = self._offset_history_alias.get(var) if series_key is None else None
            if alias is not None:
                # 아직 준비되지 않은 지표의 0.0/부분값을 이력에 쌓지 않는다.
                code = f"({code} if {self._alias_ready_expr(alias)} else None)"
            lines.append(f"{indent}self._push_history(symbol, '{var}', {code})")
        return "\n".join(lines)

    def _offset_operand(self, name: str, side: str, var: str, back: int) -> tuple[str, str]:
        """(대입문, 변수명) — `back` 봉 전 값을 지역변수에 받는다."""
        local = f"{name}_{side}"
        return f"            {local} = self._bar_ago(symbol, '{var}', {back})", local

    def _generate_history_helper(self) -> str:
        """알고리즘에 심는 값 이력 헬퍼.

        `maxlen` 을 필요한 깊이로 잘라 둔다 — 백테스트 한 번에 수십만 봉이
        도는데 전량을 들고 있을 이유가 없다.
        """
        if not self._offset_history:
            return ""
        return f'''
    def _push_history(self, symbol, name, value):
        """봉 마감 시점의 값을 이력에 넣는다(오른쪽이 최신)."""
        series = self.value_history[symbol].get(name)
        if series is None:
            series = deque(maxlen={self._offset_depth + 1})
            self.value_history[symbol][name] = series
        series.append(value)

    def _bar_ago(self, symbol, name, back):
        """`back` 봉 전 값. 이력이 모자라면 None — 조건이 거짓이 된다.

        `back` 은 1 이상이다. 이력은 **봉이 끝난 뒤** 쌓이므로, 현재 봉을
        평가하는 시점에 `series[-1]` 이 직전 봉 값이다.
        """
        series = self.value_history[symbol].get(name)
        if series is None or len(series) < back:
            return None
        return series[-back]
'''

    def _generate_benchmark_helper(self) -> str:
        """승인된 beta/alpha 공식을 생성 코드 안에 한 번만 심는다."""
        if not self._benchmark_defs:
            return ""
        return '''
    def _update_benchmark_indicator(self, symbol, alias, timestamp, asset_close, alpha):
        """동일 timestamp 교집합만으로 population beta/봉당 alpha(%) 계산."""
        target = self.indicators[symbol][alias + "__target"]
        latest = self.benchmark_latest.get(target)
        if latest is None or latest[0] != timestamp:
            self.indicators[symbol][alias] = float("nan")
            return
        benchmark_close = latest[1]
        if (not math.isfinite(asset_close) or not math.isfinite(benchmark_close)
                or asset_close <= 0 or benchmark_close <= 0):
            self.indicators[symbol][alias] = float("nan")
            return

        previous = self.indicators[symbol][alias + "__previous_pair"]
        self.indicators[symbol][alias + "__previous_pair"] = (asset_close, benchmark_close)
        if previous is None:
            self.indicators[symbol][alias] = float("nan")
            return
        asset_return = asset_close / previous[0] - 1.0
        benchmark_return = benchmark_close / previous[1] - 1.0
        if not math.isfinite(asset_return) or not math.isfinite(benchmark_return):
            self.indicators[symbol][alias] = float("nan")
            return

        returns = self.indicators[symbol][alias + "__returns"]
        returns.append((asset_return, benchmark_return))
        period = self.indicators[symbol][alias + "__period"]
        if len(returns) < period:
            self.indicators[symbol][alias] = float("nan")
            return
        mean_asset = sum(pair[0] for pair in returns) / period
        mean_benchmark = sum(pair[1] for pair in returns) / period
        covariance = sum(
            (pair[0] - mean_asset) * (pair[1] - mean_benchmark)
            for pair in returns
        ) / period
        variance = sum(
            (pair[1] - mean_benchmark) ** 2 for pair in returns
        ) / period
        if variance <= 2.220446049250313e-16:
            self.indicators[symbol][alias] = float("nan")
            return
        beta = covariance / variance
        self.indicators[symbol][alias] = (
            100.0 * (mean_asset - beta * mean_benchmark) if alpha else beta
        )
'''

    @staticmethod
    def _sanitize_var_name(name: str) -> str:
        """alias → 유효한 Python 식별자 변환.

        괄호·공백·특수문자를 _ 로 치환합니다.
        숫자로 시작하는 이름에는 ind_ prefix를 추가합니다.
        예: 'SMA(단기)' → 'SMA_단기', 'RSI (14)' → 'RSI_14', '2sma' → 'ind_2sma'
        """
        import re
        sanitized = re.sub(r'[^a-zA-Z0-9_\uAC00-\uD7A3]', '_', name)
        sanitized = re.sub(r'_+', '_', sanitized).strip('_')
        if not sanitized:
            return '_indicator'
        if sanitized[0].isdigit():
            sanitized = f'ind_{sanitized}'
        return sanitized

    def _build_sanitized_alias_map(self) -> Dict[str, str]:
        """alias → collision-free Python 식별자 매핑 구축.

        서로 다른 alias가 sanitization 후 같은 이름으로 충돌할 경우
        _2, _3 suffix를 붙여 고유성을 보장합니다.
        """
        seen_sanitized: Dict[str, str] = {}  # sanitized_name → original alias
        alias_map: Dict[str, str] = {}

        for alias in list(self._indicator_map.keys()) + list(self._candlestick_map.keys()):
            base = self._sanitize_var_name(alias)
            if base not in seen_sanitized:
                seen_sanitized[base] = alias
                alias_map[alias] = base
            else:
                # 충돌: suffix로 보정
                n = 2
                while f"{base}_{n}" in seen_sanitized:
                    n += 1
                resolved = f"{base}_{n}"
                seen_sanitized[resolved] = alias
                alias_map[alias] = resolved
                logger.warning(
                    f"alias sanitization 충돌: '{alias}' → '{resolved}' "
                    f"('{seen_sanitized[base]}'와 동일한 Python 식별자)"
                )

        return alias_map

    def _get_sanitized_alias(self, alias: str) -> str:
        """alias의 collision-free Python 식별자 반환."""
        return self._sanitized_alias_map.get(alias, self._sanitize_var_name(alias))

    def _collect_series_refs(self) -> list[tuple[str, str]]:
        """`collect_series_refs()` 위임. 코드젠과 데이터 준비가 **같은 함수**를
        써야 "코드는 15분봉을 보는데 CSV 는 일봉" 같은 어긋남이 안 생긴다."""
        return collect_series_refs(self.schema)

    def _collect_series_refs_impl(self) -> list[tuple[str, str]]:
        """전략이 참조하는 (계열 대상, 주기) 조합.

        `series_target: kospi` + `series_timeframe: 1d` 처럼 **대상 종목과 주기가
        기본 구독과 다른** 조건을 찾는다. LEAN 에서는 이걸 consolidator 로
        만들어야 하는데, 종전에는 스키마에 필드조차 없어 조용히 무시됐다.

        반환은 정렬된 목록이라 코드 생성이 결정적이다 — 순서가 흔들리면
        같은 전략인데 매번 다른 코드가 나온다.
        """
        refs: set[tuple[str, str]] = set()

        def walk(cond) -> None:
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    walk(sub)
            elif isinstance(cond, ConditionSchema):
                target = (cond.series_target or "self").strip() or "self"
                timeframe = (cond.series_timeframe or "context").strip()
                if timeframe:
                    refs.add((target, timeframe))

        walk(self.schema.entry)
        walk(self.schema.exit)
        trading = getattr(self.schema, "trading", None)
        if trading is not None:
            walk(trading)
        return sorted(refs)

    def _max_candle_offset(self) -> int:
        """조건이 참조하는 가장 먼 과거 봉(N봉 전).

        `RollingWindow` 크기를 정한다. 종전 코드젠은 `prev_values` 로 **직전 1개**만
        들고 있어 `candle_offset_bars: 3` 을 표현할 수 없었다.
        """
        deepest = 0

        def walk(cond) -> None:
            nonlocal deepest
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    walk(sub)
            elif isinstance(cond, ConditionSchema):
                offset = cond.candle_offset_bars or 0
                if offset > deepest:
                    deepest = offset

        walk(self.schema.entry)
        walk(self.schema.exit)
        trading = getattr(self.schema, "trading", None)
        if trading is not None:
            walk(trading)
        return deepest

    def _validate_indicators(self) -> None:
        """지표 파라미터 검증 + 조건 alias 정합성 검증"""
        for indicator in self._unique_indicators:
            result = IndicatorValidator.validate(indicator.id, indicator.params)
            if not result.is_valid:
                result.raise_if_invalid()

            indicator.params = IndicatorValidator.resolve_params(indicator.id, indicator.params)

            for warning in result.warnings:
                logger.warning(f"[{indicator.id}] {warning}")

        self._validate_condition_aliases()
        for alias, output in self._collect_all_indicator_outputs():
            info = get_indicator_info(self._indicator_map[alias].id)
            if info is None:
                raise ValueError(f"INDICATOR_UNSUPPORTED: indicators.{alias}")
            if output != "value" and output not in (info.outputs or {}):
                raise ValueError(f"OUTPUT_UNSUPPORTED: indicators.{alias}.output={output}")

    def _validate_condition_aliases(self) -> None:
        """조건에서 참조하는 indicator alias가 실제 indicators에 정의되어 있는지 검증.

        정의되지 않은 alias를 사용하면 런타임 KeyError가 발생하므로
        코드 생성 전에 명확한 오류 메시지를 제공합니다.

        예: indicators에 SMA(단기)/SMA(장기) 가 있는데 조건이 sma_1/sma_2를 참조하면 오류.
        """
        defined_aliases = set(self._indicator_map.keys()) | PRICE_FIELDS | {f"session.{f}" for f in SESSION_FIELDS}
        self._uses_session = False

        unknown: list[str] = []

        def collect(cond) -> None:
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    collect(sub)
            elif isinstance(cond, ConditionSchema):
                for source in (cond.indicator, cond.compare_to):
                    if isinstance(source, str) and source.startswith("fund."):
                        raise ValueError("HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE: " + source)
                    if isinstance(source, str) and source.startswith("session."):
                        self._uses_session = True
                if cond.indicator and cond.indicator not in defined_aliases:
                    unknown.append(f"indicator '{cond.indicator}'")
                if (
                    cond.compare_to
                    and isinstance(cond.compare_to, str)
                    and cond.compare_to not in defined_aliases
                ):
                    unknown.append(f"compare_to '{cond.compare_to}'")

        collect(self.schema.entry)
        collect(self.schema.exit)

        if unknown:
            defined_list = sorted(defined_aliases - PRICE_FIELDS)
            raise ValueError(
                f"조건에서 정의되지 않은 indicator alias 참조: {', '.join(set(unknown))}. "
                f"정의된 alias 목록: {defined_list}. "
                f"지표 alias를 변경했다면 조건에서 참조하는 alias도 함께 수정해야 합니다."
            )

    # ------------------------------------------------------------------
    # 지표 위 지표 (`source` 체이닝)
    # ------------------------------------------------------------------

    @staticmethod
    def _indicator_source(indicator) -> Optional[str]:
        """close 가 아닌 `source` 값(내장 가격 필드 또는 다른 지표 alias). 없으면 None."""
        if indicator.id not in IndicatorValidator.SOURCE_CAPABLE_INDICATORS:
            return None
        raw = (indicator.params or {}).get("source")
        if not isinstance(raw, str) or not raw.strip() or raw.strip().lower() == "close":
            return None
        return raw.strip()

    @classmethod
    def _is_builtin_source(cls, source: str) -> bool:
        return source.lower() in IndicatorValidator.BUILTIN_SOURCES

    def _order_indicators_by_source(self, indicators):
        """`source` 의존성 기준 위상 정렬(안정). 순환·알 수 없는 원천은 거절한다."""
        by_alias = {(ind.alias or ind.id): ind for ind in indicators}
        for ind in indicators:
            source = self._indicator_source(ind)
            if source and not self._is_builtin_source(source) and source not in by_alias:
                raise ValueError(
                    f"INDICATOR_SOURCE_INVALID: indicators.{ind.alias or ind.id}.source: "
                    f"지표 '{ind.alias or ind.id}'의 입력 원천 '{source}'을(를) 찾을 수 없습니다"
                )
        ordered: list = []
        state: Dict[str, int] = {}

        def visit(alias: str, chain: list) -> None:
            if state.get(alias) == 2:
                return
            if state.get(alias) == 1:
                raise ValueError(
                    "INDICATOR_SOURCE_CYCLE: 지표 입력 원천(source) 순환 참조가 감지되었습니다: "
                    + " -> ".join(chain + [alias])
                )
            state[alias] = 1
            ind = by_alias[alias]
            source = self._indicator_source(ind)
            if source and not self._is_builtin_source(source):
                visit(source, chain + [alias])
            state[alias] = 2
            ordered.append(ind)

        for ind in indicators:
            visit(ind.alias or ind.id, [])
        return ordered

    def _validate_source_series(self) -> None:
        """부모·자식 지표의 계열(종목·시간봉) 정합.

        부모가 조건에 직접 쓰이지 않아 명시 계열이 없으면 자식 계열을 상속한다.
        명시 계열이 자식과 다르거나 부모가 beta/alpha 면 조용히 틀리게 계산하지 않고 거절한다.
        """
        scopes = collect_indicator_series(self.schema)
        primary = ("self", self._normalize_tf(self.config.interval))

        def series_key(alias: str):
            if alias in scopes:
                target, timeframe = scopes[alias]
                pair = (target, self._effective_tf(timeframe))
                return None if pair == primary else self._series_key(*pair)
            return self._alias_series.get(alias)

        for ind in reversed(self._unique_indicators):
            source = self._indicator_source(ind)
            if not source or self._is_builtin_source(source):
                continue
            alias = ind.alias or ind.id
            parent = self._indicator_map[source]
            if parent.id in ("beta", "alpha"):
                raise ValueError(
                    f"INDICATOR_SOURCE_INVALID: indicators.{alias}.source: 지표 '{alias}'의 입력 원천 "
                    f"'{source}'은(는) 벤치마크 지표({parent.id})라 사용할 수 없습니다"
                )
            child_key = series_key(alias)
            if source in scopes:
                if series_key(source) != child_key:
                    raise ValueError(
                        f"INDICATOR_SOURCE_INVALID: indicators.{alias}.source: 지표 '{alias}'의 입력 원천 "
                        f"'{source}'은(는) 다른 종목·시간봉 계열이라 사용할 수 없습니다"
                    )
            elif child_key is not None:
                self._alias_series[source] = child_key

    def _deferred_source_aliases(self) -> set[str]:
        """부모가 커스텀 지표 또는 supertrend.direction 인 `source` 지표(체인 포함)."""
        deferred: set[str] = set()
        for ind in self._unique_indicators:
            alias = ind.alias or ind.id
            source = self._indicator_source(ind)
            if not source or self._is_builtin_source(source):
                continue
            parent = self._indicator_map.get(source)
            if parent is None:
                continue
            parent_output = getattr(parent, "output", None) or "value"
            if parent.id in CUSTOM_INDICATOR_IDS:
                deferred.add(alias)
            elif parent.id == "supertrend" and parent_output == "direction":
                deferred.add(alias)
            elif source in deferred:
                deferred.add(alias)
        return deferred

    def _source_parent_direction_aliases(self, series_key: Optional[str]) -> list:
        found, seen = [], set()
        for ind in self._unique_indicators:
            alias = ind.alias or ind.id
            if self._alias_series.get(alias) != series_key:
                continue
            source = self._indicator_source(ind)
            if not source or self._is_builtin_source(source):
                continue
            parent = self._indicator_map.get(source)
            if parent is None:
                continue
            parent_output = getattr(parent, "output", None) or "value"
            if parent.id == "supertrend" and parent_output == "direction":
                parent_alias = parent.alias or parent.id
                if parent_alias not in seen:
                    seen.add(parent_alias)
                    found.append(parent)
        return found

    def _generate_source_parent_direction_lines(
        self, series_key: Optional[str], bar_var: str, price_var: str, indent: str
    ) -> List[str]:
        """source 부모로 쓰이는 supertrend.direction 을 현재 봉에서 먼저 계산한다."""
        lines: List[str] = []
        for parent in self._source_parent_direction_aliases(series_key):
            alias = parent.alias or parent.id
            suffix = self._sanitize_var_name(alias)
            st_ref = f"self.indicators[symbol]['{alias}']"
            dir_ref = f"self.indicators[symbol]['{alias}__dir']"
            lines.append(f"{indent}if {st_ref}.IsReady:")
            lines.append(f"{indent}    st_val_{suffix} = {st_ref}.Current.Value")
            lines.append(f"{indent}    st_close_{suffix} = {price_var}")
            lines.append(f"{indent}    st_prev_{suffix} = {dir_ref} if '{alias}__dir' in self.indicators[symbol] else 1.0")
            lines.append(
                f"{indent}    {dir_ref} = 1.0 if st_close_{suffix} > st_val_{suffix} "
                f"else (-1.0 if st_close_{suffix} < st_val_{suffix} else st_prev_{suffix})"
            )
        return lines

    def _generate_source_update_lines(
        self, series_key: Optional[str], bar_var: str, indent: str, *, late: bool = False
    ) -> List[str]:
        """`source` 를 쓰는 지표의 갱신 코드(부모 갱신 직후, 위상 순서).

        `late=True` 는 커스텀 지표·supertrend.direction 부모에 의존하는 체인으로,
        커스텀 갱신과 방향 계산 **뒤**에 실행해야 1봉 지연이 없다.
        """
        lines: List[str] = []
        deferred = self._deferred_source_aliases()
        for ind in self._unique_indicators:
            source = self._indicator_source(ind)
            alias = ind.alias or ind.id
            if not source or self._alias_series.get(alias) != series_key:
                continue
            if (alias in deferred) != late:
                continue
            target = f"self.indicators[symbol]['{alias}']"
            if self._is_builtin_source(source):
                field = source.lower()
                o, h, l, c, v = (f"float({bar_var}.{name})" for name in ("Open", "High", "Low", "Close", "Volume"))
                expr = {
                    "open": o, "high": h, "low": l, "close": c, "volume": v,
                    "hl2": f"({h} + {l}) / 2.0",
                    "hlc3": f"({h} + {l} + {c}) / 3.0",
                    "ohlc4": f"({o} + {h} + {l} + {c}) / 4.0",
                }[field]
                lines.append(f"{indent}if '{alias}' in self.indicators[symbol]:")
                lines.append(f"{indent}    {target}.Update({bar_var}.Time, Decimal(str({expr})))")
                continue
            parent = self._indicator_map[source]
            parent_output = getattr(parent, "output", None) or "value"
            ready = f"getattr(self.indicators[symbol].get('{source}'), 'IsReady', True)"
            value = self._indicator_value_expr(source, parent_output)
            lines.append(f"{indent}if '{alias}' in self.indicators[symbol] and '{source}' in self.indicators[symbol] and {ready}:")
            lines.append(f"{indent}    _src_val = float({value})")
            lines.append(f"{indent}    if math.isfinite(_src_val):")
            lines.append(f"{indent}        {target}.Update({bar_var}.Time, Decimal(str(_src_val)))")
        return lines

    def _get_tradebar_indicator_aliases(
        self, series_key: Optional[str] = None
    ) -> tuple[List[str], List[str]]:
        """지표를 TradeBar 필요/불필요로 분류

        Args:
            series_key: None 이면 **기본 구독**으로 갱신할 지표들, 계열키가 오면
                그 계열 봉으로 갱신할 지표들. 보조 계열 지표를 주 봉으로도
                갱신하면 일봉 이평이 15분마다 한 칸씩 나아가 버린다.

        Returns:
            (tradebar_required, decimal_only) - 각각의 alias 리스트
        """
        tradebar_required = []
        decimal_only = []

        # 커스텀 지표는 .Update() 루프에서 제외 (정수/부동소수 카운터로 관리)
        # beta/alpha도 LS benchmark와 timestamp 교집합을 직접 계산한다.
        custom_ids = CUSTOM_INDICATOR_IDS

        for ind in self._unique_indicators:
            if ind.id in custom_ids:
                continue
            alias = ind.alias or ind.id
            if self._alias_series.get(alias) != series_key:
                continue
            if self._indicator_source(ind):
                continue  # `source` 지표는 부모 갱신 직후 별도 코드로 갱신한다.
            info = get_indicator_info(ind.id)
            if info and info.requires_tradebar:
                tradebar_required.append(alias)
            else:
                decimal_only.append(alias)

        return tradebar_required, decimal_only

    def _generate_custom_logic(self) -> tuple[str, str]:
        """커스텀 로직 코드 생성

        BaseStrategy.get_custom_lean_code()가 반환하는 커스텀 로직을 처리합니다.

        Returns:
            (custom_init, custom_logic) - Initialize용 코드와 OnData용 코드
        """
        if self._base_strategy is None:
            return "", ""

        custom_code = self._base_strategy.get_custom_lean_code()
        if custom_code is None:
            return "", ""

        # 커스텀 로직에 필요한 변수 초기화 코드 생성
        # 변수 패턴: self.variable_name[symbol] 형태
        custom_vars = set()

        # 일반적인 커스텀 변수 패턴 검색
        import re
        patterns = [
            r'self\.(\w+)\[symbol\]',  # self.var_name[symbol]
        ]

        for pattern in patterns:
            matches = re.findall(pattern, custom_code)
            custom_vars.update(matches)

        # 기본 변수 제외 (이미 초기화됨)
        excluded = {
            'indicators', 'candlesticks', 'prev_values',
            'entry_prices', 'high_prices', 'Portfolio', 'Securities'
        }
        custom_vars -= excluded

        # Initialize 코드 생성
        init_lines = []
        for var_name in sorted(custom_vars):
            init_lines.append(f"        self.{var_name} = {{}}")

        custom_init = "\n".join(init_lines)

        # OnData 코드 (들여쓰기 조정)
        # 이미 커스텀 코드에 적절한 들여쓰기가 포함되어 있음
        custom_logic = f'''
            # === 커스텀 로직 ==={custom_code}'''

        return custom_init, custom_logic

    def _generate_indicator_update_code(
        self,
        tradebar_indicators: List[str],
        decimal_indicators: List[str],
        *,
        bar_var: str = "bar",
        price_var: str = "price",
        tradebar_var: str = "trade_bar",
        indent: str = "            ",
        force_tradebar: Optional[bool] = None,
        series_key: Optional[str] = None,
    ) -> str:
        """지표 업데이트 코드 생성

        TradeBar가 필요한 지표와 decimal-only 지표를 분리하여 업데이트합니다.

        Args:
            tradebar_indicators: TradeBar 업데이트가 필요한 지표 alias 목록
            decimal_indicators: decimal 업데이트 가능한 지표 alias 목록
            bar_var/price_var/tradebar_var: 어느 봉으로 갱신할지. 보조 계열
                블록에서 같은 코드를 다른 봉으로 재사용하기 위해 뺐다.
            force_tradebar: None 이면 "TradeBar 지표가 있거나 캔들스틱이 있으면"
                생성. 보조 계열에는 캔들스틱이 없으므로 False 를 준다.

        Returns:
            지표 업데이트 코드
        """
        lines = []

        # TradeBar가 필요한 지표가 있거나 캔들스틱이 있으면 TradeBar 생성
        needs_tradebar = bool(tradebar_indicators) or bool(force_tradebar)
        if force_tradebar is None:
            needs_tradebar = needs_tradebar or bool(self.schema.candlesticks)

        if needs_tradebar:
            lines.append(f'''{indent}# TradeBar 생성 (TradeBar 필요 지표/캔들스틱용)
{indent}{tradebar_var} = TradeBar()
{indent}{tradebar_var}.Time = {bar_var}.Time
{indent}{tradebar_var}.Open = {bar_var}.Open
{indent}{tradebar_var}.High = {bar_var}.High
{indent}{tradebar_var}.Low = {bar_var}.Low
{indent}{tradebar_var}.Close = {bar_var}.Close
{indent}{tradebar_var}.Volume = {bar_var}.Volume''')

        # Decimal-only 지표 업데이트
        if decimal_indicators:
            decimal_aliases_str = str(decimal_indicators)
            lines.append(f'''
{indent}# Decimal-only 지표 업데이트
{indent}for alias in {decimal_aliases_str}:
{indent}    if alias in self.indicators[symbol]:
{indent}        self.indicators[symbol][alias].Update({bar_var}.Time, {price_var})''')

        # TradeBar 필요 지표 업데이트
        if tradebar_indicators:
            tradebar_aliases_str = str(tradebar_indicators)
            lines.append(f'''
{indent}# TradeBar 필요 지표 업데이트
{indent}for alias in {tradebar_aliases_str}:
{indent}    if alias in self.indicators[symbol]:
{indent}        self.indicators[symbol][alias].Update({tradebar_var})''')

        # `source`(내장 가격 필드·다른 지표 값)를 입력으로 쓰는 지표: 부모 갱신 뒤, 위상 순서
        source_lines = self._generate_source_update_lines(series_key, bar_var, indent)
        if source_lines:
            lines.append(f"\n{indent}# source 입력 지표 업데이트 (지표 위 지표)")
            lines.extend(source_lines)

        return "\n".join(lines)
    
    def generate(
        self,
        symbols: List[str],
        start_date: str,
        end_date: str,
        initial_capital: Optional[float] = None,
    ) -> str:
        """Lean 코드 생성
        
        Args:
            symbols: 종목 코드 리스트
            start_date: 시작일 (YYYY-MM-DD)
            end_date: 종료일 (YYYY-MM-DD)
            initial_capital: 초기 자본 (None이면 config 사용)
        
        Returns:
            Lean Python 알고리즘 코드
        """
        from kis_backtest.core.risk_policy import validate_policy
        if self.schema.risk:
            validate_policy(self.schema.risk.policy, self.config.interval)
        capital = initial_capital or self.config.initial_capital
        self._benchmark_targets = resolve_runtime_benchmark_targets(
            self.schema, self.config, symbols
        )
        scopes = collect_indicator_series(self.schema)
        self._benchmark_targets = {
            pair: target if (scopes.get(pair[1], ('self', 'context'))[0], self._effective_tf(scopes.get(pair[1], ('self', 'context'))[1])) == ('self', self._normalize_tf(self.config.interval))
            else target + '@' + self._effective_tf(scopes[pair[1]][1])
            for pair, target in self._benchmark_targets.items()
        }
        self._benchmark_defs = set(self._benchmark_targets.values())
        
        # 코드 생성
        code_parts = [
            self._generate_header(),
            self._generate_data_class(),
            TICK_SOURCE,
            self._generate_fee_model(),
        ]
        
        # 슬리피지 모델 추가 (설정된 경우만)
        slippage_model = self._generate_slippage_model()
        if slippage_model:
            code_parts.append(slippage_model)
        
        if self.schema.risk and self.schema.risk.stop_loss_pct is not None:
            code_parts.append(self._generate_fill_model())
        code_parts.append(self._generate_algorithm(symbols, start_date, end_date, capital))
        
        code = "\n\n".join(code_parts)
        try:
            compile(code, "<lean_generated>", "exec")
        except SyntaxError as e:
            raise ValueError(f"생성된 Lean 코드 구문 오류 (line {e.lineno}): {e.msg}")
        return code
    
    def _generate_header(self) -> str:
        """파일 헤더 생성"""
        # 캔들스틱 패턴 import 생성
        candlestick_imports = ""
        if self.schema.candlesticks:
            # 사용되는 캔들스틱 클래스 수집
            lean_classes = set()
            for cs in self.schema.candlesticks:
                pattern_info = CANDLESTICK_REGISTRY.get(cs.id)
                if pattern_info and pattern_info.lean_class not in PROJECT_CLASSES:
                    lean_classes.add(pattern_info.lean_class)

            if lean_classes:
                classes_str = ", ".join(sorted(lean_classes))
                candlestick_imports = f"\nfrom QuantConnect.Indicators.CandlestickPatterns import {classes_str}"

        if any(cs.id in {"upside_tasuki_gap", "downside_tasuki_gap"} for cs in self.schema.candlesticks):
            candlestick_imports += DIRECTIONAL_SOURCE
        if any(CANDLESTICK_REGISTRY[cs.id].lean_class in PROJECT_CLASSES for cs in self.schema.candlesticks if cs.id in CANDLESTICK_REGISTRY):
            candlestick_imports += PROJECT_SOURCE

        slippage_info = f"\n슬리피지: {self.config.slippage * 100:.2f}%" if self.config.slippage > 0 else ""
        header = f'''자동 생성된 Lean 알고리즘
전략: {self.schema.name}
ID: {self.schema.id}
생성일: {datetime.now().isoformat()}
수수료율: {self.config.commission_rate * 100:.4f}%
거래세율: {self._tax_header()}{slippage_info}
'''
        return f'''{header!r}

from AlgorithmImports import *
from datetime import datetime, timedelta, timezone
from collections import deque
from zoneinfo import ZoneInfo
import math{candlestick_imports}{self._minute_defs_source()}'''
    
    def _generate_data_class(self) -> str:
        """커스텀 데이터 클래스 생성"""
        class_name, store_market = EQUITY_DATA_CLASSES[
            "us" if self.config.market == "us" else "krx"
        ]
        base = emit_equity_data_class(class_name, store_market, self._is_daily_interval())
        if self.config.market != "us":
            base = self._generate_krx_auxiliary_data_classes(base)
        return (base + self._generate_result_benchmark_data_class()
                + self._generate_auxiliary_data_classes() + self._generate_runtime_benchmark_data_class())

    def _generate_result_benchmark_data_class(self) -> str:
        if not self._is_daily_interval() or not self.config.benchmark_symbol:
            return ""
        market = self.config.market
        return f'''
class ResultBenchmarkData(PythonData):
    """Canonical daily index for performance reporting only."""

    def GetSource(self, config, date, isLive):
        source = f"/Data/index/{market}/daily/{{config.Symbol.Value.lower()}}.csv"
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None
        cols = line.split(',')
        data = ResultBenchmarkData()
        data.Symbol = config.Symbol
        data.Time = datetime.strptime(cols[0], "%Y%m%d")
        data.Value = float(cols[4])
        data["Close"] = data.Value
        return data
'''

    def _generate_auxiliary_data_classes(self):
        classes = []
        for key in sorted(self._series_defs):
            classes.append(f'''
class Aux_{key}(PythonData):
    def GetSource(self, config, date, isLive):
        return SubscriptionDataSource(f"/Data/auxiliary/{key}/{{config.Symbol.Value.lower()}}.csv", SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        cols = line.strip().split(',')
        if len(cols) != 6:
            raise ValueError('SERIES_INPUT_UNAVAILABLE: malformed auxiliary row')
        data = Aux_{key}()
        data.Symbol = config.Symbol
        data.Time = datetime.strptime(cols[0], "%Y%m%d %H:%M:%S")
        data.EndTime = data.Time
        data.Value = float(cols[4])
        for field, value in zip(('Open', 'High', 'Low', 'Close', 'Volume'), cols[1:]):
            data[field] = float(value)
        return data
''')
        return "\n".join(classes)

    def _generate_runtime_benchmark_data_class(self) -> str:
        if not self._benchmark_defs:
            return ""
        timeframe = self._normalize_tf(self.config.interval)
        daily = timeframe in {"1d", "1w", "1mo", "1y"}
        parser = (
            'datetime.strptime(cols[0], "%Y%m%d")'
            if daily
            else 'datetime.strptime(cols[0], "%Y%m%d %H:%M")'
        )
        market = "us" if self.config.market == "us" else "krx"
        return f'''


class RuntimeBenchmarkData(PythonData):
    """LS-only beta/alpha benchmark — primary series와 같은 확정 봉 timestamp."""

    def GetSource(self, config, date, isLive):
        target = config.Symbol.Value.lower()
        tf = "{timeframe}"
        source = f"/Data/index/{market}/{timeframe}/{{target}}.csv"
        if '@' in target:
            target, tf = target.rsplit('@', 1)
            source = f"/Data/index/{market}/{{tf}}/{{target}}.aux.csv"
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None
        data = RuntimeBenchmarkData()
        data.Symbol = config.Symbol
        try:
            cols = line.split(",")
            data.Time = datetime.strptime(cols[0], "%Y%m%d %H:%M:%S") if len(cols[0]) == 17 else {parser}
            data.EndTime = data.Time
            data.Value = float(cols[4])
            data["Close"] = float(cols[4])
        except Exception:
            return None
        return data
'''

    def _is_daily_interval(self) -> bool:
        return self.config.interval in {"1d", "1w", "1mo", "1y"}

    def _lean_resolution(self) -> str:
        return "Resolution.Daily" if self._is_daily_interval() else "Resolution.Minute"

    def _internal_account_currency(self) -> str:
        """계좌 통화. **종목 표시통화와 반드시 같아야 한다.**

        종전에는 국장 분봉일 때만 "USD" 를 강제했다. 그런데 종목은
        `SymbolProperties(..., "KRW", ...)` 로 KRW 표시라, USD 계좌가 KRW
        종목을 평가하려면 환율 피드가 필요하다. 그게 없으니 LEAN 이
        "security does not have an accurate price" 로 주문 수량 계산을 포기하고
        **모든 주문이 조용히 사라졌다** — 신호 936건에 체결 0건.
        일봉은 KRW 라 정상 체결되던 것과 대조된다.
        """
        return self.config.currency or PROFILES[self.config.market]["currency"]

    def _generate_krx_auxiliary_data_classes(self, primary: str) -> str:
        """Preserve the existing index and auxiliary subscription visibility."""
        # 지수는 **주 구독 주기와 무관하게 항상 일봉**이다. 분봉 지수는
        # 수집하지 않으므로 종전처럼 주기를 따라가면 분봉 전략에서
        # `/Data/index/krx/minute/kospi.csv` 라는 없는 파일을 가리켰다.
        index_source = 'f"/Data/index/krx/daily/{symbol}.csv"'
        # 분봉 주 구독 위에 얹는 일봉 계열은 **그날 장이 끝난 뒤**에야 보여야
        # 한다. 안 그러면 D일 09:15 봉을 판단하면서 D일 일봉 종가를 이미 아는
        # 미래참조가 된다(실측: 코스피 레짐이 03-04 below 인데 03-05 09:15 에
        # 진입 — 03-05 일봉이 ABOVE 라서). Rust
        # `series_loader::DAILY_VISIBILITY_SHIFT_SECS` 와 **같은 16시간**이다.
        # 일봉 주 구독에서는 두 계열의 주기가 같아 어긋날 일이 없고, 벤치마크
        # (beta/alpha)가 종목 일봉과 같은 슬라이스에 와야 하므로 밀지 않는다.
        index_parser = 'datetime.strptime(cols[0], "%Y%m%d")'
        daily_shift = "" if self._is_daily_interval() else DAILY_VISIBILITY_SHIFT_EXPR
        index_parser += daily_shift

        # 보조 계열용 일봉 클래스. LEAN 은 커스텀 데이터 Symbol 을
        # (타입, 티커)로 만들기 때문에 같은 종목의 분봉과 일봉을 함께 구독하려면
        # **타입이 달라야** 한다. 같은 타입으로 두 번 AddData 하면 Slice 에서
        # 한 키로 겹쳐 둘 중 하나가 사라진다.
        # 분봉 보조 계열용 클래스 — 주기마다 하나. LEAN 은 커스텀 데이터
        # Symbol 을 (타입, 티커)로 만들어서 같은 종목을 다른 주기로 함께
        # 구독하려면 타입이 달라야 한다.
        #
        # 국장 저장 분봉과 resample_bars 출력은 끝 라벨이다. 이미 완성 시각이므로
        # Rust shift_visibility처럼 추가 지연 없이 그 시각부터 보인다.
        minute_series_classes = ""
        minute_tfs = sorted({
            meta["timeframe"]
            for meta in self._series_defs.values()
            if meta["target"] == "self" and re.fullmatch(r"\d+m", meta["timeframe"])
        })
        for tf in minute_tfs:
            minutes = int(tf[:-1])
            minute_series_classes += f'''


class KRXEquityM{minutes}(PythonData):
    """한국 주식 {tf} 보조 계열 — 저장된 끝 시각부터 가시"""

    def GetSource(self, config, date, isLive):
        symbol = config.Symbol.Value.lower()
        source = f"/Data/equity/krx/minute_{tf}/{{symbol}}.csv"
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None

        data = KRXEquityM{minutes}()
        data.Symbol = config.Symbol

        try:
            cols = line.split(",")
            data.Time = datetime.strptime(cols[0], "%Y%m%d %H:%M")
            data.Value = float(cols[4])
            data["Open"] = float(cols[1])
            data["High"] = float(cols[2])
            data["Low"] = float(cols[3])
            data["Close"] = float(cols[4])
            data["Volume"] = float(cols[5])
        except Exception:
            return None

        return data'''

        daily_series_class = ""
        if any(
            meta["target"] == "self" and not re.fullmatch(r"\d+m", meta["timeframe"])
            for meta in self._series_defs.values()
        ):
            daily_series_class = '''


class KRXEquityDaily(PythonData):
    """한국 주식 일봉 — 분봉 주 구독에 얹는 보조 계열"""

    def GetSource(self, config, date, isLive):
        symbol = config.Symbol.Value.lower()
        source = f"/Data/equity/krx/daily/{symbol}.csv"
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None

        data = KRXEquityDaily()
        data.Symbol = config.Symbol

        try:
            cols = line.split(",")
            # 일봉 D 는 D 일 장중에 아직 확정되지 않았다 — 16시간 밀어
            # 다음 세션부터 보이게 한다(미래참조 차단).
            data.Time = datetime.strptime(cols[0], "%Y%m%d") + timedelta(hours=16)
            data.Value = float(cols[4])
            data["Open"] = float(cols[1])
            data["High"] = float(cols[2])
            data["Low"] = float(cols[3])
            data["Close"] = float(cols[4])
            data["Volume"] = float(cols[5])
        except Exception:
            return None

        return data

'''
        return minute_series_classes + daily_series_class + primary + '''


class KRXIndex(PythonData):
    """한국 지수 커스텀 데이터 (KOSPI 벤치마크용)"""

    def GetSource(self, config, date, isLive):
        symbol = config.Symbol.Value.lower()
        source = ''' + index_source + '''
        return SubscriptionDataSource(source, SubscriptionTransportMedium.LocalFile, FileFormat.Csv)

    def Reader(self, config, line, date, isLive):
        if not line.strip():
            return None

        data = KRXIndex()
        data.Symbol = config.Symbol

        try:
            cols = line.split(",")
            data.Time = ''' + index_parser + '''
            data.Value = float(cols[4])  # 종가
            data["Open"] = float(cols[1])
            data["High"] = float(cols[2])
            data["Low"] = float(cols[3])
            data["Close"] = float(cols[4])
            data["Volume"] = float(cols[5]) if len(cols) > 5 and cols[5] else 0.0
        except Exception:
            return None

        return data'''
    
    def _tax_header(self) -> str:
        if self.config.us_sell_fees is not None:
            return "SEC·TAF 체결일 기간표(거래세 없음)"
        if self.config.sell_tax_schedule:
            return "종목별 체결일 기간표"
        return f"{self.config.tax_rate * 100:.2f}%"

    def _fee_tables(self) -> tuple[dict[str, float], dict[str, list[tuple]]]:
        """생성 코드에 넣을 종목별 수수료와 (from, to, 증권거래세, 농특세) 기간표."""
        commissions = dict(self.config.commission_rates or {})
        schedule = {
            symbol: [
                (row["from"] or "0000-01-01", row["to"] or "9999-12-31", row["securities_tax"], row["rural_tax"])
                for row in rows
            ]
            for symbol, rows in (self.config.sell_tax_schedule or {}).items()
        }
        return commissions, schedule

    def _generate_fee_model(self) -> str:
        """수수료 모델 생성"""
        currency = self._internal_account_currency()
        return f'''
from decimal import Decimal, ROUND_CEILING

{FILL_SOURCE}

class CustomFeeModel(FeeModel):
    """수수료 모델: 종목별 수수료(매수·매도), 매도는 체결일 기간표의 증권거래세+농특세(각각 원 미만 절사)"""
    
    SLIP_RATE = {self.config.slippage}

    PROFILE = {PROFILES[self.config.market]!r}
    US_SELL_FEES = {self.config.us_sell_fees!r}

    def __init__(self, market, product, commission, tax_periods, symbol="", pending_gap_fill_prices=None):
        self.market, self.product = market, product
        self.commission, self.tax_periods = commission, tax_periods
        self.symbol = symbol
        # 손절 시가 갭 청산은 시가로 체결되므로 수수료·세금도 그 체결가 기준이어야 한다.
        self.pending_gap_fill_prices = pending_gap_fill_prices

    def _sell_taxes(self, trading_date):
        for start, end, securities_tax, rural_tax in self.tax_periods:
            if start <= trading_date <= end:
                return securities_tax, rural_tax
        raise ValueError("COST_HISTORY_UNAVAILABLE: " + trading_date)

    def _fill_price(self, price, is_buy, trading_date):
        return execution_fill_price(price, self.SLIP_RATE, is_buy, trading_date,
                                    self.market, self.product, self.PROFILE)

    def GetOrderFee(self, parameters):
        # `Order.GetValue` 는 **견적가(Security.Price = 종가)** 기준이다 — 체결가가
        # 아니다. 매도 체결은 틱 내림이라 종가보다 낮은데 세금을 종가로 물면
        # 건당 ~20원 과대 청구되고, 187거래에 ~1,900원이 누적되어 다음 매수의
        # `floor(현금 ÷ 주당비용)` 경계에서 1주가 갈렸다(실측). 체결가를
        # 슬리피지 모델과 같은 규칙으로 재현해 그 기준으로 청구한다.
        is_buy = parameters.Order.Direction == OrderDirection.Buy
        quantity = abs(parameters.Order.Quantity)
        price = float(parameters.Security.Price)
        if self.pending_gap_fill_prices and getattr(parameters.Order, "Tag", "") == "STOP_LOSS_GAP":
            price = float(self.pending_gap_fill_prices.get(getattr(parameters.Order, "Symbol", None), price))
        trading_date = parameters.Security.GetLastData().Time.strftime("%Y-%m-%d")
        scale = self.PROFILE["scale"]
        gross_units = round(self._fill_price(price, is_buy, trading_date) * scale) * int(quantity)
        value = gross_units / scale
        # 수수료·증권거래세·농특세는 **각각 원 미만 절사** — Rust `ledger_charge` 와
        # 같은 십진 곱(이진 부동소수 곱은 700,000×0.015% 를 104.999… 로 만들어 1원 갈린다).
        fee = self._floor_charge(gross_units, self.commission) / scale
        if not is_buy and self.US_SELL_FEES is not None:
            fee += self._regulatory_fee(value, int(quantity), trading_date)
        elif not is_buy:
            securities_tax, rural_tax = self._sell_taxes(trading_date)
            fee += self._floor_charge(value, securities_tax) + self._floor_charge(value, rural_tax)
        return OrderFee(CashAmount(round(fee * scale) / scale, "{currency}"))

    def _regulatory_fee(self, gross, quantity, trading_date):
        fees = self.US_SELL_FEES
        if fees["status"].get(self.symbol) == "exempt":
            return 0.0
        def period(key):
            for row in fees[key]:
                if row["from"] <= trading_date <= (row["to"] or "9999-12-31"):
                    return row
            raise ValueError("COST_HISTORY_UNAVAILABLE: " + trading_date)
        sec, taf = period("sec"), period("taf")
        def cents_up(value):
            return float((value * 100).to_integral_value(rounding=ROUND_CEILING) / 100)
        sec_fee = cents_up(Decimal(repr(float(gross))) * Decimal(str(sec["rate"]))) if gross > 0 and sec["rate"] > 0 else 0
        taf_fee = cents_up(min(Decimal(quantity) * Decimal(str(taf["per_share"])), Decimal(str(taf["cap"])))) if quantity > 0 else 0
        return sec_fee + taf_fee

    @staticmethod
    def _floor_charge(value, rate):
        return math.floor(Decimal(repr(float(value))) * Decimal(repr(float(max(rate, 0.0)))))'''
    
    def _generate_fill_model(self) -> str:
        """손절 시가 갭 체결 모델. Rust 는 STOP_LOSS 청산을 시가 기준가로 체결한다."""
        return f'''
class CustomFillModel(ImmediateFillModel):
    """`STOP_LOSS_GAP` 태그 주문만 봉 시가(KRX 호가단위·슬리피지 반영)로 체결한다."""

    SLIP_RATE = {self.config.slippage}

    PROFILE = {PROFILES[self.config.market]!r}

    def __init__(self, algorithm):
        super().__init__()
        self.algorithm = algorithm

    def MarketFill(self, asset, order):
        fill = super().MarketFill(asset, order)
        gap = self.algorithm._pending_gap_fill_price.get(order.Symbol)
        if gap is None or getattr(order, "Tag", "") != "STOP_LOSS_GAP":
            return fill
        meta = self.algorithm.krx_instruments.get(order.Symbol.Value, {{}})
        fill.FillPrice = execution_fill_price(gap, self.SLIP_RATE, int(order.Direction) == 0,
                                              asset.GetLastData().Time.strftime("%Y-%m-%d"),
                                              meta.get("market", ""), meta.get("product", ""), self.PROFILE)
        return fill
'''

    def _generate_slippage_model(self) -> str:
        """슬리피지 모델 생성 - KRX 호가 단위 기반 KRXSlippageModel"""
        return f'''class KRXSlippageModel:
    SLIP_RATE = {self.config.slippage}

    PROFILE = {PROFILES[self.config.market]!r}

    def __init__(self, market, product):
        self.market, self.product = market, product

    def GetSlippageApproximation(self, asset, order):
        price = float(asset.Price)
        if price <= 0:
            return 0.0
        target = execution_fill_price(price, self.SLIP_RATE, int(order.Direction) == 0,
                                      asset.GetLastData().Time.strftime("%Y-%m-%d"),
                                      self.market, self.product, self.PROFILE)
        return float(abs(target - price))
'''

    def _generate_algorithm(
        self,
        symbols: List[str],
        start_date: str,
        end_date: str,
        capital: float,
    ) -> str:
        """Algorithm 클래스 생성"""
        self._multi_symbol = len(symbols) > 1
        data_class = EQUITY_DATA_CLASSES["us" if self.config.market == "us" else "krx"][0]
        resolution = self._lean_resolution()
        symbols_literal = repr(symbols)

        # 지표 초기화 코드 생성 (중복 제거됨)
        indicator_init, warmup = self._generate_indicator_init()

        # 캔들스틱 초기화 코드 생성
        candlestick_init, cs_warmup = self._generate_candlestick_init()
        warmup = max(warmup, cs_warmup)
        # 봉 개수를 달력일로 환산. 거래일은 달력일의 약 70% 이므로 넉넉히 잡고,
        # 넘치게 워밍업해도 SetStartDate 이후부터만 매매하므로 결과에 영향이 없다.
        warmup_days = int(warmup * 1.6) + 14

        # 지표값 가져오기 코드 생성
        custom_indicator_updates = self._generate_indicator_values(updates_only=True)
        indicator_values = self._generate_indicator_values(include_updates=False)

        # 커스텀 지표·supertrend.direction 부모에 의존하는 `source` 체인은
        # 부모의 현재 봉 값이 계산된 뒤(준비 확인 전) 위상 순서로 갱신한다.
        deferred_source_parts: list[str] = []
        direction_lines = self._generate_source_parent_direction_lines(
            None, "bar", "price", " " * 12
        )
        if direction_lines:
            deferred_source_parts.append("            # source 부모 supertrend.direction 현재 봉 계산")
            deferred_source_parts.extend(direction_lines)
        late_source_lines = self._generate_source_update_lines(
            None, "bar", " " * 12, late=True
        )
        if late_source_lines:
            deferred_source_parts.append("            # source 입력 지표 업데이트 (커스텀·슈퍼트렌드 부모, 현재 봉)")
            deferred_source_parts.extend(late_source_lines)
        deferred_source_updates = "\n".join(deferred_source_parts)

        # 캔들스틱값 가져오기 코드 생성
        candlestick_values = self._generate_candlestick_values()

        # 이전값 업데이트 코드 생성
        prev_update = self._generate_prev_update()

        # 진입/청산 조건 생성 (스키마 기반)
        entry_condition = self._generate_condition(self.schema.entry, "entry")
        exit_condition = self._generate_condition(self.schema.exit, "exit")

        # 리스크 관리 코드 생성
        risk_init, risk_check, risk_update = self._generate_risk_management()
        policy = self.schema.risk.policy if self.schema.risk else {}
        entry_window_check = ""
        order_window = self.config.session if (
            self.config.market == "us" and not self._is_daily_interval()
            and self.config.session in ("premarket", "regular", "after", "daytime")) else None
        if order_window:
            # LEAN `bar.Time` 은 봉 **종료** 시각이다. 시작 시각을 복원해(`us_bar_start_lines`)
            # 선택한 주문창(자정을 넘는 daytime 포함) 안에서만 진입한다.
            entry_window_check += "\n".join(us_bar_start_lines(order_window, self.config.interval, 12)) + "\n"
            entry_window_check += "            entry_signal = entry_signal and inside\n"
        for key, op in (("entry_after", ">="), ("entry_before", "<=")):
            if policy.get(key) is not None:
                entry_window_check += f"            entry_signal = entry_signal and (self._last_bar_time.hour * 60 + self._last_bar_time.minute {op} {policy[key]})\n"

        # 날짜는 먼저 파싱한 뒤 숫자만 생성 코드에 삽입한다.
        # 프리롤이 있으면 데이터는 그 날짜부터 읽고, 매매는 요청 시작일부터.
        data_start = self.config.data_start_date or start_date
        try:
            data_start_dt = datetime.strptime(data_start, "%Y-%m-%d")
            signal_start_dt = datetime.strptime(start_date, "%Y-%m-%d")
            end_dt = datetime.strptime(end_date, "%Y-%m-%d")
        except ValueError as exc:
            raise ValueError("start_date and end_date must use YYYY-MM-DD format") from exc
        strategy_name = self.schema.name or self.schema.id
        class_doc = f"{self.schema.name}\n\n{self.schema.description}"
        account_currency = self._internal_account_currency()
        # 소수점 자본(미장 USD)을 절사하지 않는다. 정수면 기존 표기를 유지한다.
        capital_literal = int(capital) if float(capital).is_integer() else repr(float(capital))
        symbol_cash_init = ("        self.symbol_cash = {}" if self._multi_symbol else "")
        symbol_cash_line = (f"\n            self.symbol_cash[symbol] = {float(capital)!r} / {len(symbols)}"
                            if self._multi_symbol else "")
        
        # 캔들스틱 딕셔너리 초기화 (캔들스틱이 있는 경우만)
        candlestick_dict_init = ""
        candlestick_update = ""
        if self.schema.candlesticks:
            candlestick_dict_init = "            self.candlesticks[symbol] = {}"
            candlestick_update = "\n".join(
                f"            self.candlesticks[symbol]['{alias}'].Update(trade_bar)"
                for alias in self._candlestick_map if alias not in self._alias_series
            )
            candlestick_update += "\n" + "\n".join(
                f"            self._push_history(symbol, '{var}', {code})"
                for var, code in (self._offset_history.get(None) or {}).items()
                if code.startswith("self.candlesticks[")
            )

        # TradeBar 필요 지표와 decimal-only 지표 분류
        tradebar_indicators, decimal_indicators = self._get_tradebar_indicator_aliases()

        # 지표 업데이트 코드 생성
        indicator_update_code = self._generate_indicator_update_code(
            tradebar_indicators, decimal_indicators
        )

        # 커스텀 로직 코드 생성
        custom_init, custom_logic = self._generate_custom_logic()

        # KRX 커스텀 데이터는 명시적인 심볼 속성/거래시간이 필요
        replay_zone = ("UTC" if self._is_daily_interval()
                       else "America/New_York" if self.config.market == "us" else "Asia/Seoul")
        krx_security_setup = """
        self.krx_exchange_hours = SecurityExchangeHours.AlwaysOpen(self.TimeZone)
"""

        # 성과보고용 benchmark. beta/alpha 계산 계열은 아래의 LS-only
        # RuntimeBenchmarkData로 따로 구독하며 이 심볼을 재사용하지 않는다.
        benchmark_setup = "\n        self.SetBenchmark(lambda _dt: 0)\n"
        if self._is_daily_interval() and self.config.benchmark_symbol:
            benchmark = result_benchmark_by_id(self.config.benchmark_symbol)
            if benchmark is None or (benchmark["market"] == "us") != (self.config.market == "us"):
                raise ValueError("unsupported result benchmark")
            benchmark_setup = f'''
        # Performance reporting only; strategy beta/alpha uses its own inputs.
        benchmark_properties = SymbolProperties("{benchmark['id']}", "{benchmark['currency']}", 1, 1, 1, "{benchmark['id']}")
        result_benchmark = self.AddData(ResultBenchmarkData, "{benchmark['id']}", benchmark_properties, self.krx_exchange_hours, Resolution.Daily).Symbol
        self.SetBenchmark(result_benchmark)
'''

        benchmark_target_map: Dict[str, Dict[str, str]] = {}
        for (symbol, alias), target in sorted(self._benchmark_targets.items()):
            benchmark_target_map.setdefault(symbol, {})[alias] = target
        runtime_benchmark_setup = ""
        if self._benchmark_defs:
            runtime_lines = [
                f"        self.benchmark_target_by_symbol = {benchmark_target_map!r}",
                "        self.benchmark_symbols = {}",
                "        self.benchmark_latest = {}",
            ]
            for target in sorted(self._benchmark_defs):
                if self.config.market == "krx":
                    runtime_lines.extend([
                        f'        benchmark_properties = SymbolProperties("{target}", "KRW", 1, 1, 1, "{target}")',
                        f'        self.benchmark_symbols["{target}"] = self.AddData(RuntimeBenchmarkData, "{target}", benchmark_properties, self.krx_exchange_hours, {resolution}).Symbol',
                    ])
                else:
                    runtime_lines.extend([
                        f'        benchmark_properties = SymbolProperties("{target}", "{account_currency}", 1, {1 / PROFILES[self.config.market]["scale"]}, 1, "{target}")',
                        f'        self.benchmark_symbols["{target}"] = self.AddData(RuntimeBenchmarkData, "{target}", benchmark_properties, self.krx_exchange_hours, {resolution}).Symbol',
                    ])
            runtime_benchmark_setup = "\n" + "\n".join(runtime_lines)

        subscription_add = f"""            equity_properties = SymbolProperties(symbol_str, "{account_currency}", 1, {1 if PROFILES[self.config.market]["scale"] == 1 else 1 / PROFILES[self.config.market]["scale"]}, 1, symbol_str)
            symbol = self.AddData({data_class}, symbol_str, equity_properties, self.krx_exchange_hours, {resolution}).Symbol"""

        # 보조 계열 구독
        series_subscribe = ""
        if self._series_defs:
            lines = ["            self.series_symbols[symbol] = {}", "            self.series_px[symbol] = {}"]
            for key in sorted(self._series_defs):
                lines.append(f'            self.series_symbols[symbol]["{key}"] = self.AddData('
                             f'Aux_{key}, symbol_str, equity_properties, self.krx_exchange_hours, Resolution.Minute).Symbol')
            series_subscribe = "\n" + "\n".join(lines)

        series_dict_init = ""
        if self._series_defs:
            series_dict_init = "        self.series_symbols = {}\n        self.series_px = {}"

        history_init = "        self.value_history = {}" if self._offset_history else ""
        history_symbol_init = "            self.value_history[symbol] = {}" if self._offset_history else ""
        session_init = "        self.session_values = {}" if self._uses_session else ""
        session_update = "            self._update_session(symbol, bar)" if self._uses_session else ""
        session_methods = session_helper(self.config.market,
            self.config.session or ("regular" if self.config.market == "us" else "J"),
            self._is_daily_interval(), self.config.interval) if self._uses_session else ""
        history_helper = self._generate_history_helper()
        benchmark_helper = self._generate_benchmark_helper()
        benchmark_slice_update = ""
        if self._benchmark_defs:
            benchmark_slice_update = '''
        # Slice에 실제로 함께 도착한 benchmark 봉만 기록한다. 이전 값을
        # 재사용하지 않아 누락 timestamp가 0% 수익률로 변하지 않는다.
        for target, benchmark_symbol in self.benchmark_symbols.items():
            if data.ContainsKey(benchmark_symbol):
                benchmark_bar = data[benchmark_symbol]
                self.benchmark_latest[target] = (
                    benchmark_bar.Time, float(benchmark_bar.Close)
                )
                self._forming_benchmarks.setdefault(target, {})[benchmark_bar.Time] = float(benchmark_bar.Close)
'''
        if custom_logic:
            custom_logic = ("\n            if indicators_ready and series_ready:"
                            + textwrap.indent(custom_logic, "    "))
        order_event_handler = self._generate_order_event_handler()
        gap_fill = bool(self.schema.risk and self.schema.risk.stop_loss_pct is not None)
        if gap_fill:
            # Rust 는 STOP_LOSS 청산만 시가 갭(시가가 손절선 아래)을 시가 기준으로 체결한다.
            # 손절선은 Rust 와 같은 `체결 실매입단가 × (1 − 손절%)` 이다.
            stop_pct = self.schema.risk.stop_loss_pct
            liquidate_block = (
                f"if stop_loss_hit and symbol in self.entry_prices and 0 < float(bar.Open) < self.entry_prices[symbol] * (1 - {stop_pct} / 100):\n"
                "    self._pending_gap_fill_price[symbol] = float(bar.Open)\n"
                '    self.Liquidate(symbol, tag="STOP_LOSS_GAP")\n'
                "else:\n"
                '    self.Liquidate(symbol, tag="graph exit matched: Sell")')
        else:
            liquidate_block = 'self.Liquidate(symbol, tag="graph exit matched: Sell")'
        fill_model_setup = ("\n            self.Securities[symbol].SetFillModel(CustomFillModel(self))"
                            if gap_fill else "")
        sizing_helper = self._generate_sizing_helper()
        primary_history_append = self._generate_history_appends(None, " " * 12)

        # 진입 주문 — **항상** 수량을 직접 계산해 `MarketOrder` 로 낸다.
        #
        # `SetHoldings` 는 목표 비중에서 LEAN 내부 공식(여유자금 유보 포함)으로
        # 수량을 역산해, Rust `floor(현금 ÷ 주당비용)` 과 경계에서 ±1주가
        # 갈렸다. 이제 두 엔진이 같은 공식을 쓰므로 그 잔차가 사라진다.
        #
        # `continue` 를 쓰면 안 된다 — 그 봉의 `prev_values` 갱신·이력 push 까지
        # 건너뛰어 다음 봉의 교차 판정이 썩는다(워밍업 게이트에서 이미 겪은
        # 함정이다). 주문 **만** 건너뛴다.
        entry_order = """                entry_qty = self._entry_quantity(symbol, price)
                if entry_qty > 0:
                    self.MarketOrder(symbol, entry_qty, tag=f"ENTRY: {self.strategy_name}")"""

        series_blocks = self._generate_series_blocks()
        series_ready_check = self._generate_series_ready_check()

        readiness_exclusions = self._readiness_exclusions()

        return f'''
class Algorithm(QCAlgorithm):
    {class_doc!r}

    def Initialize(self):
        self.SetTimeZone({replay_zone!r})
        self.SetStartDate({data_start_dt.year}, {data_start_dt.month}, {data_start_dt.day})
        # 요청 시작일. 이전 구간은 지표만 익히고 주문을 내지 않는다(워밍업).
        self.signal_start = datetime({signal_start_dt.year}, {signal_start_dt.month}, {signal_start_dt.day})
        self.SetEndDate({end_dt.year}, {end_dt.month}, {end_dt.day})
        self.SetAccountCurrency("{account_currency}")
        self.SetCash("{account_currency}", {capital_literal}, 1.0)
        # LEAN 은 기본 CashBook 에 USD 를 넣어두고, 계좌 통화가 USD 가 아니면
        # USD→계좌통화 환산 경로를 찾는다. 커스텀 데이터만 쓰는 백테스트에는
        # 환율 피드가 없어 분봉 셋업이 "No conversion path found" 로 죽는다.
        # 잔액 0 짜리 USD 를 지워 환산 요구 자체를 없앤다.
        if "{account_currency}" != "USD" and "USD" in self.Portfolio.CashBook:
            self.Portfolio.CashBook.Remove("USD"){krx_security_setup}{benchmark_setup}{runtime_benchmark_setup}

        self.strategy_name = {strategy_name!r}
        self.symbols = []
        # 봉 단위 equity 곡선. LEAN 자체 차트(Strategy Equity)는 수천 봉을
        # 백여 포인트로 다운샘플해서, 그걸로 계산한 샤프·변동성이 통째로
        # 왜곡된다(5분봉 실측: 표본 156개 · sharpe −45 vs 봉 단위 −12).
        self._bar_equity = []
        self._forming_closed = {{}}
        self._forming_benchmarks = {{}}
        self._forming_inputs = {{}}
        self._forming_missing = set()
        self._last_bar_time = None
        self.indicators = {{}}
        self.candlesticks = {{}}
        self.prev_values = {{}}
        self._pending_gap_fill_price = {{}}
{symbol_cash_init}
{session_init}
{series_dict_init}
{history_init}
{custom_init}
{risk_init}

        for symbol_str in {symbols_literal}:
{subscription_add}{series_subscribe}
            self.symbols.append(symbol){symbol_cash_line}
            self.indicators[symbol] = {{}}
{candlestick_dict_init}
            self.prev_values[symbol] = {{}}
{history_symbol_init}

{indicator_init}
{candlestick_init}

        # `SetWarmUp` 은 쓰지 않는다 — 프리롤 구간이 이미 백테스트 구간에
        # 포함돼 있고, 주문은 `signal_start` 로 막는다(Rust 와 같은 방식).
        # LEAN 의 여유 자금 유보(`FreePortfolioValuePercentage`, 기본 0.25%)는
        # **그대로 둔다.**
        #
        # 한때 이것이 Rust 와의 수량 차이를 만든다고 보고 껐다가 교차 일치가
        # 10/10 → 7/10 으로 악화돼 되돌렸다. 이후 실측으로 확인한 결론:
        # **유보율은 원인이 아니다.** 같은 현금에서 두 공식(LEAN 비중 역산 +
        # 0.25% 유보 / Rust `floor(현금 ÷ 단가)`)은 같은 수량을 낸다 —
        # 현금 964만·1,227만·1,000만·1,032만 네 표본에서 10/9/14/12 로 전부
        # 일치했다.
        #
        # 실제 원인은 **직전까지 누적된 현금이 295원 다른 것**이다(자본의
        # 0.0031%). 수수료·세금의 부동소수점 반올림이 거래마다 조금씩 쌓인
        # 결과이고, 종목가가 87만원이라 그 295원이 매수 가능 수량의 경계에
        # 정확히 걸려 1주가 갈렸다. 두 엔진의 누적 반올림을 비트 단위로
        # 맞추는 것은 불가능에 가깝다.

        self.krx_instruments = {self.config.krx_instruments or {}!r}
        self.commission_rates = {self._fee_tables()[0]!r}
        self.sell_tax_schedule = {self._fee_tables()[1]!r}
        for symbol in self.symbols:
            meta = self.krx_instruments.get(symbol.Value, {{}})
            self.Securities[symbol].SetFeeModel(CustomFeeModel(meta.get("market", ""), meta.get("product", ""), self._commission(symbol), self.sell_tax_schedule.get(symbol.Value, [("0000-01-01", "9999-12-31", {self.config.tax_rate}, 0.0)]), symbol.Value, self._pending_gap_fill_price))
            self.Securities[symbol].SetSlippageModel(KRXSlippageModel(meta.get("market", ""), meta.get("product", ""))){fill_model_setup}

{sizing_helper}{order_event_handler}{history_helper}{benchmark_helper}{session_methods}{self._generate_priority_exit_helper()}{self._generate_forming_helpers()}
    def _commission(self, symbol):
        """종목별 수수료율(비용 기본표 해석값). Rust `RunRequest::commission_rate_for` 와 같다."""
        return getattr(self, "commission_rates", {{}}).get(getattr(symbol, "Value", symbol), {self.config.commission_rate})

    def OnEndOfAlgorithm(self):
        """봉 단위 equity 를 결과 폴더에 남긴다. 실패해도 백테스트는 살린다."""
        try:
            import json as _json
            with open("/Results/bar_equity.json", "w") as fh:
                _json.dump(self._bar_equity, fh)
            with open("/Results/data_warnings.json", "w") as fh:
                _json.dump([f"forming 자료 없음 {{len(self._forming_missing)}}회"] if self._forming_missing else [], fh)
        except Exception as exc:
            self.Debug(f"bar_equity 기록 실패: {{exc}}")

    def OnData(self, data):{benchmark_slice_update}{series_blocks}
        for symbol in self.symbols:
            if not data.ContainsKey(symbol):
                continue

            bar = data[symbol]
            price = bar.Close
            self._last_bar_time = bar.Time
{session_update}

            # 커스텀 데이터 시가평가를 위해 현재 가격 명시적 설정
            self.Securities[symbol].SetMarketPrice(bar)

            # 지표 업데이트
{indicator_update_code}
{candlestick_update}

            # 워밍업 프리롤 구간: 지표는 위에서 갱신하고 주문만 막는다.
            #
            # 기준은 `self.Time`(알고리즘 시각)이 아니라 **봉 자체의 시각**이다.
            # AlwaysOpen 거래시간 + 커스텀 데이터에서 `self.Time` 은 봉 경계와
            # 어긋나(로그상 19:00 같은 시각) 요청 첫날 봉이 통째로 막혔다.
            # `bar.Time` 은 CSV 의 날짜를 그대로 파싱한 값이라 어긋나지 않는다.
            #
            # `continue` 가 아니라 **플래그**다. 여기서 건너뛰면 맨 아래의
            # `prev_values` 갱신도 함께 건너뛰어, 교차(cross) 판정이 쓰는
            # 직전 값이 워밍업 내내 초기값으로 남는다. 그러면 요청 첫날에
            # 있지도 않은 골든크로스가 잡힌다(sma_crossover 가 실제로 그랬다).
            # 지표·직전값은 계속 갱신하고 **주문만** 막는다.
            in_warmup = bar.Time < self.signal_start

            # (LEAN 자체 워밍업을 쓰는 경로가 남아 있을 때를 위한 가드)
            #
            # 종전에는 OnData 맨 위에서 곧바로 return 해서 **워밍업 봉이
            # 지표에 전혀 반영되지 않았다.** 그래서 프리롤 데이터를 실어도
            # 지표는 백테스트 구간 안에서야 익었고, 구간 앞머리가 死구간으로
            # 남았다(ROC(60) 이면 첫 60거래일). Rust 는 캔들 배열 전체로
            # 지표를 계산하므로 같은 전략인데 판정 시점이 갈렸다.
            if self.IsWarmingUp:
                continue

            # WTS protection pass runs before ordinary graph/risk and readiness gates.
            priority_exit_reason = None
            if not in_warmup:
                priority_exit_reason = self._priority_exit_reason(self.Portfolio[symbol].Quantity, price, bar.Time)
                if priority_exit_reason is not None:
                    self.Liquidate(symbol, tag=priority_exit_reason)

            if priority_exit_reason is None and not in_warmup and {self.schema.risk is not None and self.schema.risk.trailing_stop_pct is not None}:
                if self.Portfolio[symbol].Quantity > 0 and symbol in self.high_prices:
                    self.high_prices[symbol] = max(self.high_prices[symbol], price)
                    if price <= self.high_prices[symbol] * (1 - {self.schema.risk.trailing_stop_pct if self.schema.risk and self.schema.risk.trailing_stop_pct is not None else 0} / 100):
                        priority_exit_reason = "PROTECT_TRAIL"
                        self.Liquidate(symbol, tag=priority_exit_reason)

            # Manually driven custom helpers must consume this bar before readiness.
{custom_indicator_updates}
{deferred_source_updates}
            # 지표 준비 확인 — `continue` 가 아니라 **플래그**다. 건너뛰면 아래의
            # 직전값·이력 갱신이 함께 사라져, 준비된 첫 봉의 교차 판정이 썩는다.
            indicators_ready = all(getattr(ind, 'IsReady', True) for alias, ind in self.indicators[symbol].items() if not any(alias == source or alias.startswith(source + '_') for source in {readiness_exclusions!r}))
{series_ready_check}

            # 지표값 가져오기
{indicator_values}
{candlestick_values}

            holdings = self.Portfolio[symbol].Quantity
{custom_logic}
            stop_loss_hit = False
            if priority_exit_reason is None and not in_warmup and indicators_ready and series_ready:

                # === 진입 조건 ===
{textwrap.indent(entry_condition, "    ")}

{textwrap.indent(entry_window_check, "    ")}
                if entry_signal and holdings == 0 and not in_warmup:
{textwrap.indent(entry_order, "    ")}
                    self.Debug(f"{{self.Time}} BUY {{symbol}} | {{self.strategy_name}}")
{textwrap.indent(risk_update, "    ")}

                # === 청산 조건 ===
{textwrap.indent(exit_condition, "    ")}
{textwrap.indent(risk_check, "    ")}

                if exit_signal and holdings > 0 and not in_warmup and {policy.get("auto_sell", True)}:
{textwrap.indent(liquidate_block, "                    ")}
                    self.Debug(f"{{self.Time}} SELL {{symbol}} | {{self.strategy_name}}")

            # === 이전값 업데이트 ===
{prev_update}
{primary_history_append}

        # 봉 단위 equity 기록(워밍업 프리롤 제외). 심볼 루프 **밖** — 봉마다 한 점.
        if self._last_bar_time is not None and self._last_bar_time >= self.signal_start:
            # bar.Time 은 시장 현지 naive 시각이라 11월 US 서머타임 종료일의
            # 01:xx 두 번(fold)을 구분하지 못한다. 모호하지 않은 UtcTime 을
            # epoch 초로 남기면 로더가 시장 시간대 오프셋 키로 복원한다.
            # LEAN 버전에 따라 UtcTime 이 aware 또는 naive 일 수 있으므로
            # naive 는 UTC 로 간주하고 aware 는 UTC 로 변환한 뒤 차감한다.
            _utc_now = self.UtcTime
            if _utc_now.tzinfo is None:
                _utc_now = _utc_now.replace(tzinfo=timezone.utc)
            else:
                _utc_now = _utc_now.astimezone(timezone.utc)
            self._bar_equity.append(
                (int((_utc_now - datetime(1970, 1, 1, tzinfo=timezone.utc)).total_seconds()), float(self.Portfolio.TotalPortfolioValue))
            )'''
    
    # ------------------------------------------------------------------
    # 분봉 obv / *_divergence / higher_tf_* — Rust 엔진과 같은 유한 기준점 정의 (BT #108)
    # ------------------------------------------------------------------
    _MINUTE_DEF_IDS = {
        "obv", "macd_divergence", "rsi_divergence", "stochastic_divergence",
        "higher_tf_ema", "higher_tf_rsi_regime",
    }

    def _minute_primary(self, indicator) -> bool:
        """주 봉(분봉 구독)으로 갱신되는 지표만 분봉 정의를 쓴다.

        보조 계열(예: 분봉 전략 안의 ``obv@1d``)은 일봉 프레임이라 기존 정의를 유지한다.
        """
        return (
            indicator.id in self._MINUTE_DEF_IDS
            and not self._is_daily_interval()
            and (indicator.alias or indicator.id) not in self._alias_series
        )

    def _minute_defs_source(self) -> str:
        """``minute_defs.py`` 를 생성 코드에 그대로 싣는다(LEAN 안에서 import 불가)."""
        if not any(self._minute_primary(ind) or ind.id == "session_vwap"
                   for ind in self._unique_indicators):
            return ""
        from pathlib import Path
        source = (Path(__file__).with_name("minute_defs.py")).read_text(encoding="utf-8")
        body = source.split('"""', 2)[2]
        return "\n\n# ── minute_defs.py (Rust 엔진과 같은 분봉 지표 정의) ──" + body

    @staticmethod
    def _minute_window(ind) -> int:
        """분봉 고정 창 길이(봉 수). Rust ``requirements.rs`` 규칙표와 같은 식."""
        from kis_backtest.codegen import minute_defs as md
        p = ind.params
        if ind.id == "macd_divergence":
            return md.mtd_macd_window(max(int(p['fast']), 1), max(int(p['slow']), 1),
                                      max(int(p['pivot_span']), 1), max(int(p['lookback_bars']), 2))
        if ind.id == "rsi_divergence":
            return md.mtd_rsi_window(max(int(p['period']), 1), max(int(p['pivot_span']), 1),
                                     max(int(p['lookback_bars']), 2))
        if ind.id == "stochastic_divergence":
            return md.mtd_stochastic_window(max(int(p['k_period']), 1), max(int(p['d_period']), 1),
                                            max(int(p['pivot_span']), 1), max(int(p['lookback_bars']), 2))
        if ind.id == "higher_tf_ema":
            return md.mtd_higher_tf_ema_window(max(int(p['period']), 1))
        if ind.id == "higher_tf_rsi_regime":
            return md.mtd_higher_tf_rsi_window(max(int(p['period']), 1), max(int(p['lookback_bars']), 1))
        return 1

    def _minute_us(self) -> str:
        return "True" if self.config.market == "us" else "False"

    def _minute_shift(self) -> int:
        """US minute bars reach LEAN end-labelled (``lean_backend/equity_data.py``) while
        the Rust engine keys on the bar start: shift back one interval. KR: 0."""
        if self.config.market != "us":
            return 0
        text = self._normalize_tf(self.config.interval)
        digits = text[:-1]
        if not digits.isdigit():
            raise ValueError(f"MINUTE_INTERVAL_UNSUPPORTED: {self.config.interval}")
        return int(digits) * (60 if text.endswith("h") else 1)

    def _minute_init_lines(self, ind, alias) -> tuple:
        """(초기화 줄, 워밍업 봉 수)."""
        us = self._minute_us()
        p = ind.params
        slot = f"self.indicators[symbol]['{alias}']"
        if ind.id == "obv":
            return [f"            {slot} = SessionOBV({us}, {self._minute_shift()})"], 1
        nan_pair = "{'bull': float('nan'), 'bear': float('nan')}"
        if ind.id == "macd_divergence":
            window = self._minute_window(ind)
            return [f"            {slot} = {nan_pair}", f"            {slot[:-2]}__closes'] = []"], window
        if ind.id == "rsi_divergence":
            window = self._minute_window(ind)
            return [f"            {slot} = {nan_pair}", f"            {slot[:-2]}__closes'] = []"], window
        if ind.id == "stochastic_divergence":
            window = self._minute_window(ind)
            return [
                f"            {slot} = {nan_pair}",
                f"            {slot[:-2]}__closes'] = []",
                f"            {slot[:-2]}__highs'] = []",
                f"            {slot[:-2]}__lows'] = []",
            ], window
        group = max(int(p['group_bars']), 1)
        period = max(int(p['period']), 1)
        if ind.id == "higher_tf_ema":
            window = self._minute_window(ind)
            lines = [f"            {slot} = float('nan')"]
        else:
            window = self._minute_window(ind)
            lines = [f"            {slot} = {nan_pair}"]
        lines.append(f"            {slot[:-2]}__state'] = MinuteHigherTf({us}, {group}, {window}, {self._minute_shift()})")
        return lines, window

    def _minute_update_lines(self, ind, alias) -> list:
        us = self._minute_us()
        p = ind.params
        slot = f"self.indicators[symbol]['{alias}']"
        buf = lambda name: f"self.indicators[symbol]['{alias}__{name}']"  # noqa: E731
        lines = [f"            # {ind.id} 분봉: 고정 창 재시드 정의(Rust 엔진과 동일)"]
        if ind.id in {"macd_divergence", "rsi_divergence", "stochastic_divergence"}:
            if ind.id == "macd_divergence":
                fast, slow = max(int(p['fast']), 1), max(int(p['slow']), 1)
                signal = max(int(p['signal']), 1)
                span, lookback = max(int(p['pivot_span']), 1), max(int(p['lookback_bars']), 2)
                window = self._minute_window(ind)
                call = f"mtd_macd_divergence(closes, {fast}, {slow}, {signal}, {span}, {lookback})"
            elif ind.id == "rsi_divergence":
                period = max(int(p['period']), 1)
                span, lookback = max(int(p['pivot_span']), 1), max(int(p['lookback_bars']), 2)
                window = self._minute_window(ind)
                call = f"mtd_rsi_divergence(closes, {period}, {span}, {lookback})"
            else:
                k, d = max(int(p['k_period']), 1), max(int(p['d_period']), 1)
                span, lookback = max(int(p['pivot_span']), 1), max(int(p['lookback_bars']), 2)
                window = self._minute_window(ind)
                call = f"mtd_stochastic_divergence(highs, lows, closes, {k}, {d}, {span}, {lookback})"
            lines.append(f"            closes = {buf('closes')}")
            lines.append("            closes.append(price)")
            lines.append(f"            if len(closes) > {window}: closes.pop(0)")
            if ind.id == "stochastic_divergence":
                lines.append(f"            highs = {buf('highs')}")
                lines.append(f"            lows = {buf('lows')}")
                lines.append("            highs.append(float(bar.High))")
                lines.append("            lows.append(float(bar.Low))")
                lines.append(f"            if len(highs) > {window}: highs.pop(0)")
                lines.append(f"            if len(lows) > {window}: lows.pop(0)")
            lines.append(f"            if len(closes) >= {window}:")
            lines.append(f"                bull_signal, bear_signal = {call}")
            lines.append(f"                {slot} = {{'bull': bull_signal, 'bear': bear_signal}}")
            lines.append("            else:")
            lines.append(f"                {slot} = {{'bull': float('nan'), 'bear': float('nan')}}")
            return lines
        period = max(int(p['period']), 1)
        lines.append(f"            htf_state = {buf('state')}")
        lines.append("            if htf_state.update(bar.Time, price):")
        if ind.id == "higher_tf_ema":
            lines.append(f"                {slot} = mtd_higher_tf_ema(htf_state, {period})")
        else:
            lookback = max(int(p['lookback_bars']), 1)
            lines.append(
                f"                bull_signal, bear_signal = mtd_higher_tf_rsi_regime("
                f"htf_state, {period}, {lookback}, {float(p['bull_floor'])!r}, {float(p['bear_ceiling'])!r})"
            )
            lines.append(f"                {slot} = {{'bull': bull_signal, 'bear': bear_signal}}")
        return lines

    def _generate_indicator_init(self) -> tuple:
        """지표 초기화 코드 생성 (중복 제거)

        멀티 아웃풋 지표(MACD, Bollinger)는 한 번만 초기화합니다.
        """
        lines = []
        # Actual indicator requirements; service data fetching retains its own
        # minimum history floor. This number is not a substitute readiness gate.
        max_warmup = 0
        initialized_aliases = set()
        alias_warmup: Dict[str, int] = {}

        for indicator in self._unique_indicators:
            # alias 기준으로 중복 제거 (같은 alias면 이미 초기화됨)
            alias = indicator.alias or indicator.id
            if alias in initialized_aliases:
                continue
            initialized_aliases.add(alias)

            if self._minute_primary(indicator):
                minute_lines, minute_warmup = self._minute_init_lines(indicator, alias)
                lines.extend(minute_lines)
                max_warmup = max(max_warmup, minute_warmup)
                continue

            if indicator.id == "session_vwap":
                shift = 0 if self._is_daily_interval() else self._minute_shift()
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    f"SessionVWAP({self._minute_us()}, {shift})"
                )
                max_warmup = max(max_warmup, 2)
                continue

            # 커스텀 지표 처리
            if indicator.id == "consecutive":
                alias = indicator.alias or indicator.id
                lines.append(f"            self.indicators[symbol]['{alias}'] = 0  # consecutive counter")
                max_warmup = max(max_warmup, 2)
                continue

            if indicator.id == "disparity":
                alias = indicator.alias or indicator.id
                period = indicator.params['period']
                lines.append(f"            self.indicators[symbol]['{alias}_sma'] = self.SMA(symbol, {period})")
                max_warmup = max(max_warmup, period + 5)
                continue

            if indicator.id == "volatility_ind":
                alias = indicator.alias or indicator.id
                period = indicator.params['period']
                lines.append(f"            self.indicators[symbol]['{alias}_returns'] = []  # daily returns buffer")
                lines.append(f"            self.indicators[symbol]['{alias}_period'] = {period}")
                max_warmup = max(max_warmup, period + 5)
                continue

            if indicator.id == "change":
                alias = indicator.alias or indicator.id
                lines.append(f"            self.indicators[symbol]['{alias}'] = 0  # daily change %")
                max_warmup = max(max_warmup, 2)
                continue

            if indicator.id == "returns":
                alias = indicator.alias or indicator.id
                period = indicator.params.get("period", 10)
                lines.append(f"            self.indicators[symbol]['{alias}_roc'] = self.ROCP(symbol, {period})")
                max_warmup = max(max_warmup, period + 5)
                continue

            if indicator.id == "highest_high":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "lowest_low":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "high_pullback_level":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "low_rebound_level":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "recent_extrema_band":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'high_ref': float('nan'), 'low_ref': float('nan'), 'high_trigger': float('nan'), 'low_trigger': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "high_breakout_level":
                alias = indicator.alias or indicator.id
                lookback = indicator.params['lookback_bars']
                offset = indicator.params['offset_bars']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                max_warmup = max(max_warmup, lookback + offset + 2)
                continue

            if indicator.id == "ma_gap_pct":
                alias = indicator.alias or indicator.id
                fast_period = max(int(indicator.params['fast_period']), 1)
                slow_period = max(int(indicator.params['slow_period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'gap_pct': float('nan'), 'change_pct': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__closes'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__gaps'] = []")
                max_warmup = max(max_warmup, max(fast_period, slow_period) + lookback + 2)
                continue

            if indicator.id == "price_source":
                alias = indicator.alias or indicator.id
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'close': float('nan'), 'open': float('nan'), 'high': float('nan'), 'low': float('nan'), 'volume': float('nan'), 'change': float('nan')}"
                )
                max_warmup = max(max_warmup, 2)
                continue

            if indicator.id in {"foreign_net_buy", "inst_net_buy", "retail_net_buy"}:
                alias = indicator.alias or indicator.id
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'value': float('nan'), 'qty': float('nan'), 'consecutive_days': float('nan')}"
                )
                max_warmup = max(max_warmup, 2)
                continue

            if indicator.id == "volume_sma":
                alias = indicator.alias or indicator.id
                period = indicator.params['period']
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__volumes'] = []")
                max_warmup = max(max_warmup, period + 2)
                continue

            if indicator.id in {"volume_ema", "turnover"}:
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__volumes'] = []")
                max_warmup = max(max_warmup, period + 2)
                continue

            if indicator.id == "volume_ratio":
                alias = indicator.alias or indicator.id
                period = indicator.params['period']
                offset = max(indicator.params['offset_bars'], 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__volumes'] = []")
                max_warmup = max(max_warmup, period + offset + 2)
                continue

            if indicator.id == "volume_spike":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__volumes'] = []")
                max_warmup = max(max_warmup, period + 2)
                continue

            if indicator.id == "ema_distance_pct":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__prices'] = []")
                max_warmup = max(max_warmup, period + 2)
                continue

            if indicator.id == "range_compression":
                alias = indicator.alias or indicator.id
                window_bars = max(int(indicator.params['window_bars']), 1)
                baseline_window_bars = max(int(indicator.params['baseline_window_bars']), 1)
                offset = max(int(indicator.params['offset_bars']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                max_warmup = max(max_warmup, window_bars + baseline_window_bars + offset + 2)
                continue

            if indicator.id in {"lower_high_count", "higher_low_count"}:
                alias = indicator.alias or indicator.id
                lookback_bars = max(int(indicator.params['lookback_bars']), 2)
                offset = max(int(indicator.params['offset_bars']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                max_warmup = max(max_warmup, lookback_bars + offset + 2)
                continue

            if indicator.id == "opening_range":
                alias = indicator.alias or indicator.id
                opening_bars = max(int(indicator.params['opening_bars']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__session'] = None")
                lines.append(f"            self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"            self.indicators[symbol]['{alias}__range_high'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__range_low'] = float('nan')")
                max_warmup = max(max_warmup, opening_bars + 2)
                continue

            if indicator.id == "time_window_guard":
                alias = indicator.alias or indicator.id
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'allow_entry': float('nan'), 'force_exit': float('nan'), 'overnight_allowed': float('nan')}"
                )
                max_warmup = max(max_warmup, 2)
                continue

            if indicator.id == "rsi_regime":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__rsi'] = self.RSI(symbol, {period})")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_values'] = []")
                max_warmup = max(max_warmup, period + lookback + 2)
                continue

            if indicator.id == "macd_divergence":
                alias = indicator.alias or indicator.id
                fast = max(int(indicator.params['fast']), 1)
                slow = max(int(indicator.params['slow']), 1)
                signal = max(int(indicator.params['signal']), 1)
                lookback = int(indicator.params['lookback_bars'])
                pivot_span = max(int(indicator.params['pivot_span']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__macd_indicator'] = MovingAverageConvergenceDivergence({fast}, {slow}, {signal}, MovingAverageType.Exponential)")
                lines.append(f"            self.indicators[symbol]['{alias}__closes'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__macd_values'] = []")
                max_warmup = max(max_warmup, IndicatorValidator._calculate_warmup('macd_divergence', indicator.params))
                continue

            if indicator.id == "rsi_divergence":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 4)
                pivot_span = max(int(indicator.params['pivot_span']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_indicator'] = self.RSI(symbol, {period})")
                lines.append(f"            self.indicators[symbol]['{alias}__closes'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_values'] = []")
                max_warmup = max(max_warmup, period + lookback + pivot_span * 2 + 2)
                continue

            if indicator.id == "stochastic_divergence":
                alias = indicator.alias or indicator.id
                k_period = max(int(indicator.params['k_period']), 1)
                d_period = max(int(indicator.params['d_period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 4)
                pivot_span = max(int(indicator.params['pivot_span']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__lows'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__closes'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__k_raw_values'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__stoch_values'] = []")
                max_warmup = max(max_warmup, k_period + d_period + lookback + pivot_span * 2 + 4)
                continue

            if indicator.id == "atr_trailing_stop":
                alias = indicator.alias or indicator.id
                atr_period = max(int(indicator.params['atr_period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 1)
                offset = max(int(indicator.params['offset_bars']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__atr'] = self.ATR(symbol, {atr_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                max_warmup = max(
                    max_warmup,
                    atr_period + 2,
                    lookback + offset + 2,
                )
                continue

            if indicator.id == "adaptive_exit":
                alias = indicator.alias or indicator.id
                lookback = max(int(indicator.params.get("lookback_bars", 12)), 1)
                offset = max(int(indicator.params.get("offset_bars", 1)), 1)
                trend_period = max(int(indicator.params.get("trend_period", 20)), 1)
                rsi_period = max(int(indicator.params.get("rsi_period", 14)), 1)
                regime_lookback = max(int(indicator.params.get("regime_lookback", 10)), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'trail_level': float('nan'), 'inhibit_exit': float('nan'), 'allow_exit': float('nan'), 'overheat_exit': float('nan'), 'bull_mode': float('nan'), 'trail_pct': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__ema'] = self.EMA(symbol, {trend_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi'] = self.RSI(symbol, {rsi_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_values'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__highs'] = []")
                max_warmup = max(
                    max_warmup,
                    lookback + offset + 2,
                    trend_period + 2,
                    rsi_period + regime_lookback + 2,
                )
                continue

            if indicator.id == "supercycle_regime":
                alias = indicator.alias or indicator.id
                trend_period = max(int(indicator.params['trend_period']), 1)
                rsi_period = max(int(indicator.params['rsi_period']), 1)
                regime_lookback = max(int(indicator.params['regime_lookback']), 1)
                atr_period = max(int(indicator.params['atr_period']), 1)
                atr_long_period = max(int(indicator.params['atr_long_period']), atr_period + 1)
                volume_period = max(int(indicator.params['volume_period']), 1)
                slope_lookback = max(int(indicator.params['slope_lookback']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'active': float('nan'), 'score': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__ema'] = self.EMA(symbol, {trend_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi'] = self.RSI(symbol, {rsi_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__atr_short'] = self.ATR(symbol, {atr_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__atr_long'] = self.ATR(symbol, {atr_long_period})")
                lines.append(f"            self.indicators[symbol]['{alias}__ema_values'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_values'] = []")
                lines.append(f"            self.indicators[symbol]['{alias}__volumes'] = []")
                max_warmup = max(
                    max_warmup,
                    trend_period + slope_lookback + 2,
                    rsi_period + regime_lookback + 2,
                    atr_long_period + 2,
                    volume_period + 3,
                )
                continue

            if indicator.id == "higher_tf_ema":
                alias = indicator.alias or indicator.id
                group_bars = max(int(indicator.params['group_bars']), 1)
                period = max(int(indicator.params['period']), 1)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__session'] = None")
                lines.append(f"            self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"            self.indicators[symbol]['{alias}__ema_indicator'] = ExponentialMovingAverage({period})")
                max_warmup = max(max_warmup, group_bars * period + 2)
                continue

            if indicator.id == "higher_tf_rsi_regime":
                alias = indicator.alias or indicator.id
                group_bars = max(int(indicator.params['group_bars']), 1)
                period = max(int(indicator.params['period']), 1)
                lookback = max(int(indicator.params['lookback_bars']), 1)
                lines.append(
                    f"            self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__session'] = None")
                lines.append(f"            self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_indicator'] = RelativeStrengthIndex({period}, MovingAverageType.Wilders)")
                lines.append(f"            self.indicators[symbol]['{alias}__rsi_values'] = []")
                max_warmup = max(max_warmup, group_bars * (period + lookback) + 2)
                continue

            if indicator.id == "beta":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 2)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__previous_pair'] = None")
                lines.append(f"            self.indicators[symbol]['{alias}__returns'] = deque(maxlen={period})")
                lines.append(f"            self.indicators[symbol]['{alias}__period'] = {period}")
                lines.append(f"            self.indicators[symbol]['{alias}__target'] = self.benchmark_target_by_symbol[symbol_str.upper()]['{alias}']")
                max_warmup = max(max_warmup, period + 1)
                continue

            if indicator.id == "alpha":
                alias = indicator.alias or indicator.id
                period = max(int(indicator.params['period']), 2)
                lines.append(f"            self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append(f"            self.indicators[symbol]['{alias}__previous_pair'] = None")
                lines.append(f"            self.indicators[symbol]['{alias}__returns'] = deque(maxlen={period})")
                lines.append(f"            self.indicators[symbol]['{alias}__period'] = {period}")
                lines.append(f"            self.indicators[symbol]['{alias}__target'] = self.benchmark_target_by_symbol[symbol_str.upper()]['{alias}']")
                max_warmup = max(max_warmup, period + 1)
                continue

            init_code, warmup = IndicatorValidator.get_lean_init_code(
                indicator.id, indicator.params, alias
            )

            # 주석에 표시 이름(name) 우선, 없으면 alias 사용
            display = indicator.name or alias
            params_str = ", ".join(f"{k}={v}" for k, v in indicator.params.items())
            lines.append(
                f"            # {display}: {indicator.id}({params_str})\n"
                f"            self.indicators[symbol]['{alias}'] = {init_code.split(' = ', 1)[1]}"
            )
            max_warmup = max(max_warmup, warmup)
            alias_warmup[alias] = warmup

        # `source` 체인은 부모가 첫 값을 낼 때부터 자식이 시작하므로
        # required(parent) + required(child) - 1 을 체인 전체로 합산한다.
        for indicator in self._unique_indicators:
            total = alias_warmup.get(indicator.alias or indicator.id)
            source = self._indicator_source(indicator)
            seen: set = set()
            while total is not None and source and not self._is_builtin_source(source) and source not in seen:
                seen.add(source)
                parent_warmup = alias_warmup.get(source)
                if parent_warmup is None:
                    break
                total += parent_warmup - 1
                source = self._indicator_source(self._indicator_map[source])
            if total is not None:
                max_warmup = max(max_warmup, total)

        return "\n".join(lines), max_warmup

    def _generate_candlestick_init(self) -> tuple:
        """캔들스틱 초기화 코드 생성

        Returns:
            (초기화 코드, warmup 기간)
        """
        if not self.schema.candlesticks:
            return "", 5

        lines = []
        max_warmup = 5

        for cs in self.schema.candlesticks:
            init_code, warmup = IndicatorValidator.get_candlestick_init_code(
                cs.id, cs.alias or cs.id
            )

            alias = cs.alias or cs.id
            # init_code는 "alias = CandlestickPatterns.Xxx()" 형태
            lean_init = init_code.split(" = ", 1)[1]
            lines.append(f"            self.candlesticks[symbol]['{alias}'] = {lean_init}")
            max_warmup = max(max_warmup, warmup)

        return "\n".join(lines), max_warmup

    def _generate_candlestick_values(self) -> str:
        """캔들스틱값 가져오기 코드 생성

        캔들스틱 패턴은 Current.Value로 신호를 반환합니다:
        - +1: 상승 신호 (bullish)
        - -1: 하락 신호 (bearish)
        - 0: 신호 없음
        """
        if not self.schema.candlesticks:
            return ""

        lines = []
        for cs in self.schema.candlesticks:
            alias = cs.alias or cs.id
            lines.append(f"            {alias}_signal = self.candlesticks[symbol]['{alias}'].Current.Value")

        return "\n".join(lines)
    
    def _collect_all_indicator_outputs(self) -> List[tuple]:
        """조건에서 사용되는 모든 지표+output 조합 수집
        
        Returns:
            List of (alias, output) tuples
        """
        outputs = set()
        
        # 지표 목록에서 수집
        for ind in self.schema.indicators:
            if ind.id not in PRICE_FIELDS:
                outputs.add((ind.alias or ind.id, ind.output or "value"))
        
        # 조건에서 수집
        def collect_from_condition(cond):
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    collect_from_condition(sub)
            elif isinstance(cond, ConditionSchema):
                # 왼쪽 지표
                if cond.indicator and cond.indicator not in PRICE_FIELDS and not cond.indicator.startswith("session."):
                    outputs.add((cond.indicator, cond.indicator_output or "value"))
                # 오른쪽 지표
                if cond.compare_to and cond.compare_to not in PRICE_FIELDS and not cond.compare_to.startswith("session."):
                    outputs.add((cond.compare_to, cond.compare_output or "value"))
        
        collect_from_condition(self.schema.entry)
        collect_from_condition(self.schema.exit)

        # 정렬해서 돌려준다 — set 순회 순서는 PYTHONHASHSEED 에 따라 달라져
        # 같은 전략인데 생성 코드의 줄 순서가 실행마다 바뀌었다. 의미는 같지만
        # 코드 diff 로 회귀를 잡을 수 없게 된다.
        return sorted(outputs)
    
    def _generate_indicator_values(self, series_key=None, updates_only=False, include_updates=True) -> str:
        """지표값 가져오기 코드 생성
        
        조건에서 사용되는 모든 지표+output 조합을 생성합니다.
        """
        lines = []
        generated_values = set()

        # 커스텀 지표 업데이트 로직
        custom_ids = CUSTOM_INDICATOR_IDS
        custom_indicators = [ind for ind in self.schema.indicators if ind.id in custom_ids
                             and self._alias_series.get(ind.alias or ind.id) == series_key]

        if custom_indicators:
            # Keep raw custom inputs separate from previous evaluated condition values.
            lines.append(f"            prev_price = self.prev_values[symbol].get('__custom_price_{series_key}', price)")

        for ind in custom_indicators:
            alias = ind.alias or ind.id

            if series_key is None and self._minute_primary(ind):
                lines.extend(self._minute_update_lines(ind, alias))
                continue

            if ind.id in {"beta", "alpha"}:
                lines.append(
                    f"            self._update_benchmark_indicator(symbol, '{alias}', "
                    f"bar.Time, float(price), {ind.id == 'alpha'})"
                )

            elif ind.id == "consecutive" and series_key is not None:
                op = '>' if ind.params['direction'] == 'up' else '<'
                lines.append(f"            if '__custom_price_{series_key}' not in self.prev_values[symbol]:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")
                lines.append("            else:")
                lines.append(f"                count = self.indicators[symbol]['{alias}']")
                lines.append("                count = count if math.isfinite(count) else 0")
                lines.append(f"                self.indicators[symbol]['{alias}'] = count + 1 if price {op} prev_price else 0")
            elif ind.id == "consecutive":
                lines.append(f"            # consecutive 카운터 업데이트")
                direction = ind.params['direction']
                if direction == "up":
                    lines.append(f"            if price > prev_price:")
                    lines.append(f"                self.indicators[symbol]['{alias}'] += 1")
                    lines.append(f"            else:")
                    lines.append(f"                self.indicators[symbol]['{alias}'] = 0")
                else:
                    lines.append(f"            if price < prev_price:")
                    lines.append(f"                self.indicators[symbol]['{alias}'] += 1")
                    lines.append(f"            else:")
                    lines.append(f"                self.indicators[symbol]['{alias}'] = 0")

            elif ind.id == "disparity":
                lines.append(f"            # disparity 이격도 계산")
                lines.append(f"            {alias}_sma_val = self.indicators[symbol]['{alias}_sma'].Current.Value")
                lines.append(f"            self.indicators[symbol]['{alias}'] = (price / {alias}_sma_val * 100) if {alias}_sma_val > 0 else 100")

            elif ind.id == "volatility_ind":
                period = ind.params['period']
                lines.append(f"            # volatility_ind 변동성 계산")
                lines.append(f"            if prev_price > 0:")
                lines.append(f"                daily_ret = (price / prev_price - 1.0) * 100.0")
                lines.append(f"                self.indicators[symbol]['{alias}_returns'].append(daily_ret)")
                lines.append(f"                buf = self.indicators[symbol]['{alias}_returns']")
                lines.append(f"                if len(buf) > {period}: buf.pop(0)")
                lines.append(f"                if len(buf) >= {period}:")
                lines.append(f"                    import statistics")
                lines.append(f"                    self.indicators[symbol]['{alias}'] = statistics.pstdev(buf)")
                lines.append(f"                else:")
                lines.append(f"                    self.indicators[symbol]['{alias}'] = 0")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = 0")

            elif ind.id == "change":
                lines.append(f"            # change 전일대비 등락률 계산")
                lines.append(f"            self.indicators[symbol]['{alias}'] = ((price - prev_price) / prev_price * 100) if prev_price > 0 else 0")

            elif ind.id == "volume_sma":
                period = ind.params['period']
                lines.append(f"            # volume_sma 최근 거래량 평균 계산")
                lines.append(f"            volumes_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"            volumes_buf.append(float(bar.Volume))")
                lines.append(f"            if len(volumes_buf) > {period}: volumes_buf.pop(0)")
                lines.append(f"            if len(volumes_buf) >= {period}:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = sum(volumes_buf) / len(volumes_buf)")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "volume_ema":
                period = max(int(ind.params['period']), 1)
                lines.append(f"            # volume_ema 거래량 지수이동평균 (SMA 시드)")
                lines.append(f"            volume_now = float(bar.Volume)")
                lines.append(f"            ema_prev = self.indicators[symbol]['{alias}']")
                lines.append(f"            if ema_prev == ema_prev:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = volume_now * (2.0 / ({period} + 1.0)) + ema_prev * (1.0 - (2.0 / ({period} + 1.0)))")
                lines.append(f"            else:")
                lines.append(f"                volumes_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"                volumes_buf.append(volume_now)")
                lines.append(f"                if len(volumes_buf) >= {period}:")
                lines.append(f"                    seed_sum = 0.0")
                lines.append(f"                    for sample in volumes_buf:")
                lines.append(f"                        seed_sum += sample")
                lines.append(f"                    self.indicators[symbol]['{alias}'] = seed_sum / {period}")

            elif ind.id == "turnover":
                period = max(int(ind.params['period']), 1)
                lines.append(f"            # turnover 종가×거래량 (period>1이면 N봉 SMA)")
                lines.append(f"            turnover_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"            turnover_buf.append(float(bar.Close) * float(bar.Volume))")
                lines.append(f"            if len(turnover_buf) > {period}: turnover_buf.pop(0)")
                lines.append(f"            if len(turnover_buf) >= {period}:")
                lines.append(f"                turnover_sum = 0.0")
                lines.append(f"                for sample in turnover_buf:")
                lines.append(f"                    turnover_sum += sample")
                lines.append(f"                self.indicators[symbol]['{alias}'] = turnover_sum / {period}")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "volume_ratio":
                period = ind.params['period']
                offset = max(ind.params['offset_bars'], 1)
                window = period + offset
                lines.append(f"            # volume_ratio 기준 봉 거래량 / 직전 평균 거래량 계산")
                lines.append(f"            volumes_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"            volumes_buf.append(float(bar.Volume))")
                lines.append(f"            if len(volumes_buf) > {window}: volumes_buf.pop(0)")
                lines.append(f"            if len(volumes_buf) >= {window}:")
                lines.append(f"                base_index = len(volumes_buf) - {offset}")
                lines.append(f"                ref_slice = volumes_buf[-{window}:base_index]")
                lines.append(f"                ref_avg = (sum(ref_slice) / len(ref_slice)) if len(ref_slice) > 0 else 0")
                lines.append(f"                base_volume = volumes_buf[base_index]")
                lines.append(f"                self.indicators[symbol]['{alias}'] = (base_volume / ref_avg) if ref_avg > 0 else float('nan')")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "volume_spike":
                period = max(int(ind.params['period']), 1)
                threshold_ratio = float(ind.params['threshold_ratio'])
                lines.append(f"            # volume_spike 현재 봉 거래량이 직전 평균 거래량 대비 임계 배수를 넘는지 계산")
                lines.append(f"            volumes_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"            volumes_buf.append(float(bar.Volume))")
                lines.append(f"            if len(volumes_buf) > {period + 1}: volumes_buf.pop(0)")
                lines.append(f"            if len(volumes_buf) >= {period + 1}:")
                lines.append(f"                ref_slice = volumes_buf[-{period + 1}:-1]")
                lines.append(f"                ref_avg = (sum(ref_slice) / len(ref_slice)) if len(ref_slice) > 0 else 0")
                lines.append(f"                current_volume = volumes_buf[-1]")
                lines.append(f"                ratio = (current_volume / ref_avg) if ref_avg > 0 else float('nan')")
                lines.append(f"                self.indicators[symbol]['{alias}'] = 1.0 if ratio == ratio and ratio >= {threshold_ratio} else 0.0")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "ema_distance_pct":
                period = max(int(ind.params['period']), 1)
                lines.append(f"            # ema_distance_pct 현재 종가가 기준 EMA에서 몇 % 위/아래에 있는지 계산")
                lines.append(f"            prices_buf = self.indicators[symbol]['{alias}__prices']")
                lines.append(f"            prices_buf.append(price)")
                lines.append(f"            if len(prices_buf) > {period}: prices_buf.pop(0)")
                lines.append(f"            if len(prices_buf) >= {period}:")
                lines.append(f"                ema_value = prices_buf[0]")
                lines.append(f"                ema_multiplier = 2.0 / ({period} + 1.0)")
                lines.append(f"                for sample in prices_buf[1:]:")
                lines.append(f"                    ema_value = ((sample - ema_value) * ema_multiplier) + ema_value")
                lines.append(f"                self.indicators[symbol]['{alias}'] = (((price - ema_value) / ema_value) * 100.0) if ema_value != 0 else float('nan')")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "range_compression":
                window_bars = max(int(ind.params['window_bars']), 1)
                baseline_window_bars = max(int(ind.params['baseline_window_bars']), 1)
                offset = max(int(ind.params['offset_bars']), 1)
                history = window_bars + baseline_window_bars + offset
                lines.append(f"            # range_compression 최근 짧은 박스 폭이 직전 더 긴 박스 폭 대비 얼마나 줄었는지 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            if len(highs_buf) > {history}: highs_buf.pop(0)")
                lines.append(f"            if len(lows_buf) > {history}: lows_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {history}:")
                lines.append(f"                current_end = len(highs_buf) - {offset}")
                lines.append(f"                current_start = current_end - {window_bars}")
                lines.append(f"                baseline_end = current_start")
                lines.append(f"                baseline_start = baseline_end - {baseline_window_bars}")
                lines.append(f"                recent_high = max(highs_buf[current_start:current_end])")
                lines.append(f"                recent_low = min(lows_buf[current_start:current_end])")
                lines.append(f"                baseline_high = max(highs_buf[baseline_start:baseline_end])")
                lines.append(f"                baseline_low = min(lows_buf[baseline_start:baseline_end])")
                lines.append(f"                recent_range = recent_high - recent_low")
                lines.append(f"                baseline_range = baseline_high - baseline_low")
                lines.append(f"                self.indicators[symbol]['{alias}'] = (recent_range / baseline_range) if baseline_range > 0 else float('nan')")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "lower_high_count":
                lookback_bars = max(int(ind.params['lookback_bars']), 2)
                offset = max(int(ind.params['offset_bars']), 1)
                history = lookback_bars + offset
                lines.append(f"            # lower_high_count 최근 N봉에서 고점이 낮아진 횟수를 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {history}: highs_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {history}:")
                lines.append(f"                window = highs_buf[-{history}:-{offset}] if {offset} > 0 else highs_buf[-{lookback_bars}:]")
                lines.append(f"                count = 0")
                lines.append(f"                for idx in range(1, len(window)):")
                lines.append(f"                    if window[idx] < window[idx - 1]:")
                lines.append(f"                        count += 1")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float(count)")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "higher_low_count":
                lookback_bars = max(int(ind.params['lookback_bars']), 2)
                offset = max(int(ind.params['offset_bars']), 1)
                history = lookback_bars + offset
                lines.append(f"            # higher_low_count 최근 N봉에서 저점이 높아진 횟수를 계산")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            if len(lows_buf) > {history}: lows_buf.pop(0)")
                lines.append(f"            if len(lows_buf) >= {history}:")
                lines.append(f"                window = lows_buf[-{history}:-{offset}] if {offset} > 0 else lows_buf[-{lookback_bars}:]")
                lines.append(f"                count = 0")
                lines.append(f"                for idx in range(1, len(window)):")
                lines.append(f"                    if window[idx] > window[idx - 1]:")
                lines.append(f"                        count += 1")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float(count)")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "opening_range":
                opening_bars = max(int(ind.params['opening_bars']), 1)
                us_intraday = self.config.market == "us" and not self._is_daily_interval()
                lines.append(f"            # opening_range 세션 첫 N개 봉 기준 범위 계산")
                body_start = len(lines)
                lines.append(f"            session_key = bar.Time.strftime('%Y-%m-%d')")
                lines.append(f"            if self.indicators[symbol]['{alias}__session'] != session_key:")
                lines.append(f"                self.indicators[symbol]['{alias}__session'] = session_key")
                lines.append(f"                self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"                self.indicators[symbol]['{alias}__range_high'] = float('nan')")
                lines.append(f"                self.indicators[symbol]['{alias}__range_low'] = float('nan')")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}"
                )
                lines.append(f"            self.indicators[symbol]['{alias}__count'] += 1")
                lines.append(f"            current_count = self.indicators[symbol]['{alias}__count']")
                lines.append(f"            if current_count <= {opening_bars}:")
                lines.append(f"                current_high = self.indicators[symbol]['{alias}__range_high']")
                lines.append(f"                current_low = self.indicators[symbol]['{alias}__range_low']")
                lines.append(f"                bar_high = float(bar.High)")
                lines.append(f"                bar_low = float(bar.Low)")
                lines.append(f"                if current_high != current_high or bar_high > current_high:")
                lines.append(f"                    self.indicators[symbol]['{alias}__range_high'] = bar_high")
                lines.append(f"                if current_low != current_low or bar_low < current_low:")
                lines.append(f"                    self.indicators[symbol]['{alias}__range_low'] = bar_low")
                lines.append(f"            if current_count >= {opening_bars}:")
                lines.append(f"                range_high = self.indicators[symbol]['{alias}__range_high']")
                lines.append(f"                range_low = self.indicators[symbol]['{alias}__range_low']")
                lines.append(f"                range_pct = ((range_high - range_low) / range_low * 100.0) if range_low > 0 else float('nan')")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                    'high': range_high,")
                lines.append(f"                    'low': range_low,")
                lines.append(f"                    'mid': (range_high + range_low) / 2.0,")
                lines.append(f"                    'range_pct': range_pct,")
                lines.append(f"                }}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}"
                )
                if us_intraday:
                    # US minute bars form one chronological pre/regular/after line:
                    # only bars inside the selected session count toward the opening
                    # range, grouped by the ET trading date (daytime rolls at 20:00).
                    body = lines[body_start + 1:]
                    del lines[body_start:]
                    lines.extend(us_bar_start_lines(
                        self.config.session or "regular", self.config.interval, 12))
                    lines.append("            if not inside:")
                    lines.append(
                        f"                self.indicators[symbol]['{alias}'] = "
                        "{'high': float('nan'), 'low': float('nan'), 'mid': float('nan'), 'range_pct': float('nan')}"
                    )
                    lines.append("            else:")
                    lines.append("                session_key = trading_day.isoformat()")
                    lines.extend("    " + line for line in body)

            elif ind.id == "time_window_guard":
                allow_after = max(int(ind.params.get("allow_entry_after_hhmm", 0)), 0)
                allow_before = max(int(ind.params.get("allow_entry_before_hhmm", 0)), 0)
                force_exit = max(int(ind.params.get("force_exit_at_hhmm", 0)), 0)
                allow_overnight = 1.0 if float(ind.params.get("allow_overnight", 0.0)) >= 0.5 else 0.0
                lines.append(f"            # time_window_guard HHMM 신규 진입 창과 강제 청산 시각 계산")
                lines.append(f"            current_hhmm = int(bar.EndTime.strftime('%H%M'))")
                lines.append(f"            allow_entry = 1.0")
                if allow_after > 0 and allow_before > 0:
                    if allow_after <= allow_before:
                        lines.append(f"            allow_entry = 1.0 if {allow_after} <= current_hhmm <= {allow_before} else 0.0")
                    else:
                        lines.append(f"            allow_entry = 1.0 if current_hhmm >= {allow_after} or current_hhmm <= {allow_before} else 0.0")
                elif allow_after > 0:
                    lines.append(f"            allow_entry = 1.0 if current_hhmm >= {allow_after} else 0.0")
                elif allow_before > 0:
                    lines.append(f"            allow_entry = 1.0 if current_hhmm <= {allow_before} else 0.0")
                lines.append(
                    f"            force_exit_signal = 0.0 if {allow_overnight} >= 0.5 or {force_exit} <= 0 else (1.0 if current_hhmm >= {force_exit} else 0.0)"
                )
                lines.append(f"            self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                'allow_entry': allow_entry,")
                lines.append(f"                'force_exit': force_exit_signal,")
                lines.append(f"                'overnight_allowed': {allow_overnight},")
                lines.append(f"            }}")

            elif ind.id == "rsi_regime":
                lookback = max(int(ind.params['lookback_bars']), 1)
                bull_floor = float(ind.params['bull_floor'])
                bear_ceiling = float(ind.params['bear_ceiling'])
                lines.append(f"            # rsi_regime 최근 RSI 구간의 bull/bear regime 계산")
                lines.append(f"            rsi_indicator = self.indicators[symbol]['{alias}__rsi']")
                lines.append(f"            rsi_buf = self.indicators[symbol]['{alias}__rsi_values']")
                lines.append(f"            if rsi_indicator.IsReady:")
                lines.append(f"                rsi_buf.append(float(rsi_indicator.Current.Value))")
                lines.append(f"                if len(rsi_buf) > {lookback}: rsi_buf.pop(0)")
                lines.append(f"            if len(rsi_buf) >= {lookback}:")
                lines.append(f"                min_rsi = min(rsi_buf)")
                lines.append(f"                max_rsi = max(rsi_buf)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                    'bull': 1.0 if min_rsi >= {bull_floor} else 0.0,")
                lines.append(f"                    'bear': 1.0 if max_rsi <= {bear_ceiling} else 0.0,")
                lines.append(f"                }}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )

            elif ind.id == "macd_divergence":
                lookback = int(ind.params['lookback_bars'])
                pivot_span = max(int(ind.params['pivot_span']), 1)
                window = lookback + pivot_span * 2 + 4
                required = IndicatorValidator._calculate_warmup('macd_divergence', ind.params)
                line_period = max(int(ind.params['fast']), int(ind.params['slow']))
                lines.append(f"            # macd_divergence 최근 price pivot과 MACD divergence 계산")
                lines.append(f"            macd_indicator = self.indicators[symbol]['{alias}__macd_indicator']")
                lines.append("            macd_indicator.Update(IndicatorDataPoint(bar.Time, price))")
                lines.append(f"            close_buf = self.indicators[symbol]['{alias}__closes']")
                lines.append(f"            macd_buf = self.indicators[symbol]['{alias}__macd_values']")
                lines.append(f"            close_buf.append(price)")
                lines.append(f"            macd_buf.append(float(macd_indicator.Current.Value) if macd_indicator.Samples >= {line_period} else float('nan'))")
                lines.append(f"            if len(close_buf) > {window}: close_buf.pop(0)")
                lines.append(f"            if len(macd_buf) > {window}: macd_buf.pop(0)")
                lines.append(f"            if macd_indicator.Samples >= {required} and all(math.isfinite(v) for v in macd_buf[-{lookback}:]):")
                lines.append(f"                bull_pivots = []")
                lines.append(f"                bear_pivots = []")
                lines.append(f"                upper = len(close_buf) - {pivot_span}")
                lines.append(f"                for idx in range(max({pivot_span}, len(close_buf) - {lookback}), upper):")
                lines.append(f"                    osc_val = macd_buf[idx]")
                lines.append(f"                    if osc_val != osc_val:")
                lines.append(f"                        continue")
                lines.append(f"                    price_val = close_buf[idx]")
                lines.append(f"                    window_slice = close_buf[idx-{pivot_span}:idx+{pivot_span}+1]")
                lines.append(f"                    if all(price_val < value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bull_pivots.append(idx)")
                lines.append(f"                    if all(price_val > value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bear_pivots.append(idx)")
                lines.append(f"                bull_signal = 0.0")
                lines.append(f"                if len(bull_pivots) >= 2:")
                lines.append(f"                    left = bull_pivots[-2]")
                lines.append(f"                    right = bull_pivots[-1]")
                lines.append(f"                    if close_buf[right] < close_buf[left] and macd_buf[right] > macd_buf[left]:")
                lines.append(f"                        bull_signal = 1.0")
                lines.append(f"                bear_signal = 0.0")
                lines.append(f"                if len(bear_pivots) >= 2:")
                lines.append(f"                    left = bear_pivots[-2]")
                lines.append(f"                    right = bear_pivots[-1]")
                lines.append(f"                    if close_buf[right] > close_buf[left] and macd_buf[right] < macd_buf[left]:")
                lines.append(f"                        bear_signal = 1.0")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{'bull': bull_signal, 'bear': bear_signal}}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )

            elif ind.id == "rsi_divergence":
                lookback = max(int(ind.params['lookback_bars']), 4)
                pivot_span = max(int(ind.params['pivot_span']), 1)
                window = lookback + pivot_span * 2 + 4
                lines.append(f"            # rsi_divergence 최근 price pivot과 RSI divergence 계산")
                lines.append(f"            rsi_indicator = self.indicators[symbol]['{alias}__rsi_indicator']")
                lines.append(f"            close_buf = self.indicators[symbol]['{alias}__closes']")
                lines.append(f"            rsi_buf = self.indicators[symbol]['{alias}__rsi_values']")
                lines.append(f"            close_buf.append(price)")
                lines.append(f"            rsi_buf.append(float(rsi_indicator.Current.Value) if rsi_indicator.IsReady else float('nan'))")
                lines.append(f"            if len(close_buf) > {window}: close_buf.pop(0)")
                lines.append(f"            if len(rsi_buf) > {window}: rsi_buf.pop(0)")
                lines.append(f"            if len(close_buf) >= {lookback}:")
                lines.append(f"                bull_pivots = []")
                lines.append(f"                bear_pivots = []")
                lines.append(f"                upper = len(close_buf) - {pivot_span}")
                lines.append(f"                for idx in range({pivot_span}, upper):")
                lines.append(f"                    osc_val = rsi_buf[idx]")
                lines.append(f"                    if osc_val != osc_val:")
                lines.append(f"                        continue")
                lines.append(f"                    price_val = close_buf[idx]")
                lines.append(f"                    window_slice = close_buf[idx-{pivot_span}:idx+{pivot_span}+1]")
                lines.append(f"                    if all(price_val < value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bull_pivots.append(idx)")
                lines.append(f"                    if all(price_val > value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bear_pivots.append(idx)")
                lines.append(f"                bull_signal = 0.0")
                lines.append(f"                if len(bull_pivots) >= 2:")
                lines.append(f"                    left = bull_pivots[-2]")
                lines.append(f"                    right = bull_pivots[-1]")
                lines.append(f"                    if close_buf[right] < close_buf[left] and rsi_buf[right] > rsi_buf[left]:")
                lines.append(f"                        bull_signal = 1.0")
                lines.append(f"                bear_signal = 0.0")
                lines.append(f"                if len(bear_pivots) >= 2:")
                lines.append(f"                    left = bear_pivots[-2]")
                lines.append(f"                    right = bear_pivots[-1]")
                lines.append(f"                    if close_buf[right] > close_buf[left] and rsi_buf[right] < rsi_buf[left]:")
                lines.append(f"                        bear_signal = 1.0")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{'bull': bull_signal, 'bear': bear_signal}}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )

            elif ind.id == "stochastic_divergence":
                k_period = max(int(ind.params['k_period']), 1)
                d_period = max(int(ind.params['d_period']), 1)
                lookback = max(int(ind.params['lookback_bars']), 4)
                pivot_span = max(int(ind.params['pivot_span']), 1)
                window = max(lookback + pivot_span * 2 + 4, k_period + d_period + pivot_span * 2 + 4)
                lines.append(f"            # stochastic_divergence 최근 price pivot과 Stochastic %D divergence 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            close_buf = self.indicators[symbol]['{alias}__closes']")
                lines.append(f"            raw_k_buf = self.indicators[symbol]['{alias}__k_raw_values']")
                lines.append(f"            stoch_buf = self.indicators[symbol]['{alias}__stoch_values']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            close_buf.append(price)")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(lows_buf) > {window}: lows_buf.pop(0)")
                lines.append(f"            if len(close_buf) > {window}: close_buf.pop(0)")
                lines.append(f"            raw_k = float('nan')")
                lines.append(f"            if len(close_buf) >= {k_period}:")
                lines.append(f"                hh = max(highs_buf[-{k_period}:])")
                lines.append(f"                ll = min(lows_buf[-{k_period}:])")
                lines.append(f"                raw_k = 50.0 if hh == ll else ((close_buf[-1] - ll) / (hh - ll)) * 100.0")
                lines.append(f"            raw_k_buf.append(raw_k)")
                lines.append(f"            if len(raw_k_buf) > {window}: raw_k_buf.pop(0)")
                lines.append(f"            stoch_value = float('nan')")
                lines.append(f"            if len(raw_k_buf) >= {d_period}:")
                lines.append(f"                recent_raw = raw_k_buf[-{d_period}:]")
                lines.append(f"                if all(value == value for value in recent_raw):")
                lines.append(f"                    stoch_value = sum(recent_raw) / {d_period}")
                lines.append(f"            stoch_buf.append(stoch_value)")
                lines.append(f"            if len(stoch_buf) > {window}: stoch_buf.pop(0)")
                lines.append(f"            if len(close_buf) >= {lookback}:")
                lines.append(f"                bull_pivots = []")
                lines.append(f"                bear_pivots = []")
                lines.append(f"                upper = len(close_buf) - {pivot_span}")
                lines.append(f"                for idx in range({pivot_span}, upper):")
                lines.append(f"                    osc_val = stoch_buf[idx]")
                lines.append(f"                    if osc_val != osc_val:")
                lines.append(f"                        continue")
                lines.append(f"                    price_val = close_buf[idx]")
                lines.append(f"                    window_slice = close_buf[idx-{pivot_span}:idx+{pivot_span}+1]")
                lines.append(f"                    if all(price_val < value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bull_pivots.append(idx)")
                lines.append(f"                    if all(price_val > value for pos, value in enumerate(window_slice) if pos != {pivot_span}):")
                lines.append(f"                        bear_pivots.append(idx)")
                lines.append(f"                bull_signal = 0.0")
                lines.append(f"                if len(bull_pivots) >= 2:")
                lines.append(f"                    left = bull_pivots[-2]")
                lines.append(f"                    right = bull_pivots[-1]")
                lines.append(f"                    if close_buf[right] < close_buf[left] and stoch_buf[right] > stoch_buf[left]:")
                lines.append(f"                        bull_signal = 1.0")
                lines.append(f"                bear_signal = 0.0")
                lines.append(f"                if len(bear_pivots) >= 2:")
                lines.append(f"                    left = bear_pivots[-2]")
                lines.append(f"                    right = bear_pivots[-1]")
                lines.append(f"                    if close_buf[right] > close_buf[left] and stoch_buf[right] < stoch_buf[left]:")
                lines.append(f"                        bear_signal = 1.0")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{'bull': bull_signal, 'bear': bear_signal}}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )

            elif ind.id == "atr_trailing_stop":
                lookback = max(int(ind.params['lookback_bars']), 1)
                offset = max(int(ind.params['offset_bars']), 1)
                multiplier = float(ind.params['multiplier'])
                window = lookback + offset
                lines.append(f"            # atr_trailing_stop 최근 고점과 ATR 배수를 이용한 trailing level 계산")
                lines.append(f"            atr_indicator = self.indicators[symbol]['{alias}__atr']")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window} and atr_indicator.IsReady:")
                lines.append(f"                ref_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                ref_high = max(ref_slice)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = ref_high - (float(atr_indicator.Current.Value) * {multiplier})")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "adaptive_exit":
                lookback = max(int(ind.params.get("lookback_bars", 12)), 1)
                offset = max(int(ind.params.get("offset_bars", 1)), 1)
                regime_lookback = max(int(ind.params.get("regime_lookback", 10)), 1)
                bull_floor = float(ind.params.get("bull_floor", 40.0))
                base_trail_pct = float(ind.params.get("base_trail_pct", 2.5))
                bull_trail_pct = float(ind.params.get("bull_trail_pct", 4.5))
                overheat_rsi = float(ind.params.get("overheat_rsi", 72.0))
                window = lookback + offset
                lines.append(f"            # adaptive_exit 강세 보호 구간과 동적 trailing level 계산")
                lines.append(f"            trend_indicator = self.indicators[symbol]['{alias}__ema']")
                lines.append(f"            rsi_indicator = self.indicators[symbol]['{alias}__rsi']")
                lines.append(f"            rsi_buf = self.indicators[symbol]['{alias}__rsi_values']")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if rsi_indicator.IsReady:")
                lines.append(f"                rsi_buf.append(float(rsi_indicator.Current.Value))")
                lines.append(f"                if len(rsi_buf) > {regime_lookback}: rsi_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window} and len(rsi_buf) >= {regime_lookback} and trend_indicator.IsReady and rsi_indicator.IsReady:")
                lines.append(f"                ref_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                ref_high = max(ref_slice)")
                lines.append(f"                bull_mode = 1.0 if min(rsi_buf) >= {bull_floor} and price >= float(trend_indicator.Current.Value) else 0.0")
                lines.append(f"                trail_pct = {bull_trail_pct} if bull_mode > 0.5 else {base_trail_pct}")
                lines.append(f"                allow_exit = 0.0 if bull_mode > 0.5 else 1.0")
                lines.append(f"                overheat_exit = 1.0 if allow_exit > 0.5 and float(rsi_indicator.Current.Value) >= {overheat_rsi} else 0.0")
                lines.append(f"                trail_level = ref_high * (1 - (trail_pct / 100.0))")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                    'trail_level': trail_level,")
                lines.append(f"                    'inhibit_exit': bull_mode,")
                lines.append(f"                    'allow_exit': allow_exit,")
                lines.append(f"                    'overheat_exit': overheat_exit,")
                lines.append(f"                    'bull_mode': bull_mode,")
                lines.append(f"                    'trail_pct': trail_pct,")
                lines.append(f"                }}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'trail_level': float('nan'), 'inhibit_exit': float('nan'), 'allow_exit': float('nan'), 'overheat_exit': float('nan'), 'bull_mode': float('nan'), 'trail_pct': float('nan')}"
                )

            elif ind.id == "supercycle_regime":
                slope_lookback = max(int(ind.params['slope_lookback']), 1)
                regime_lookback = max(int(ind.params['regime_lookback']), 1)
                bull_floor = float(ind.params['bull_floor'])
                min_atr_ratio = float(ind.params['min_atr_ratio'])
                min_volume_ratio = float(ind.params['min_volume_ratio'])
                min_score = float(ind.params['min_score'])
                volume_period = max(int(ind.params['volume_period']), 1)
                lines.append(f"            # supercycle_regime 강추세 점수 계산")
                lines.append(f"            trend_indicator = self.indicators[symbol]['{alias}__ema']")
                lines.append(f"            rsi_indicator = self.indicators[symbol]['{alias}__rsi']")
                lines.append(f"            atr_short_indicator = self.indicators[symbol]['{alias}__atr_short']")
                lines.append(f"            atr_long_indicator = self.indicators[symbol]['{alias}__atr_long']")
                lines.append(f"            ema_buf = self.indicators[symbol]['{alias}__ema_values']")
                lines.append(f"            rsi_buf = self.indicators[symbol]['{alias}__rsi_values']")
                lines.append(f"            volume_buf = self.indicators[symbol]['{alias}__volumes']")
                lines.append(f"            if trend_indicator.IsReady:")
                lines.append(f"                ema_buf.append(float(trend_indicator.Current.Value))")
                lines.append(f"                if len(ema_buf) > {slope_lookback + 1}: ema_buf.pop(0)")
                lines.append(f"            if rsi_indicator.IsReady:")
                lines.append(f"                rsi_buf.append(float(rsi_indicator.Current.Value))")
                lines.append(f"                if len(rsi_buf) > {regime_lookback}: rsi_buf.pop(0)")
                lines.append(f"            volume_buf.append(float(bar.Volume))")
                lines.append(f"            if len(volume_buf) > {volume_period + 1}: volume_buf.pop(0)")
                lines.append(f"            if len(ema_buf) >= {slope_lookback + 1} and len(rsi_buf) >= {regime_lookback} and len(volume_buf) >= {volume_period + 1} and trend_indicator.IsReady and rsi_indicator.IsReady and atr_short_indicator.IsReady and atr_long_indicator.IsReady:")
                lines.append(f"                score = 0.0")
                lines.append(f"                if min(rsi_buf) >= {bull_floor}:")
                lines.append(f"                    score += 1.0")
                lines.append(f"                if ema_buf[-1] > ema_buf[0] and price >= float(trend_indicator.Current.Value):")
                lines.append(f"                    score += 1.0")
                lines.append(f"                atr_ratio = float(atr_short_indicator.Current.Value) / float(atr_long_indicator.Current.Value) if float(atr_long_indicator.Current.Value) > 0 else float('nan')")
                lines.append(f"                if atr_ratio == atr_ratio and atr_ratio >= {min_atr_ratio}:")
                lines.append(f"                    score += 1.0")
                lines.append(f"                avg_volume = sum(volume_buf[:-1]) / len(volume_buf[:-1]) if len(volume_buf) > 1 else float('nan')")
                lines.append(f"                volume_ratio = (volume_buf[-1] / avg_volume) if avg_volume == avg_volume and avg_volume > 0 else float('nan')")
                lines.append(f"                if volume_ratio == volume_ratio and volume_ratio >= {min_volume_ratio}:")
                lines.append(f"                    score += 1.0")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                    'active': 1.0 if score >= {min_score} else 0.0,")
                lines.append(f"                    'score': score,")
                lines.append(f"                }}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'active': float('nan'), 'score': float('nan')}"
                )

            elif ind.id == "higher_tf_ema":
                group_bars = max(int(ind.params['group_bars']), 1)
                lines.append(f"            # higher_tf_ema 상위 봉 종가 기준 EMA 계산")
                lines.append(f"            session_key = bar.EndTime.date()")
                lines.append(f"            if self.indicators[symbol]['{alias}__session'] != session_key:")
                lines.append(f"                self.indicators[symbol]['{alias}__session'] = session_key")
                lines.append(f"                self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"            self.indicators[symbol]['{alias}__count'] += 1")
                lines.append(f"            if self.indicators[symbol]['{alias}__count'] >= {group_bars}:")
                lines.append(f"                higher_ema = self.indicators[symbol]['{alias}__ema_indicator']")
                lines.append(f"                higher_ema.Update(IndicatorDataPoint(bar.EndTime, price))")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float(higher_ema.Current.Value) if higher_ema.IsReady else float('nan')")
                lines.append(f"                self.indicators[symbol]['{alias}__count'] = 0")

            elif ind.id == "higher_tf_rsi_regime":
                group_bars = max(int(ind.params['group_bars']), 1)
                lookback = max(int(ind.params['lookback_bars']), 1)
                bull_floor = float(ind.params['bull_floor'])
                bear_ceiling = float(ind.params['bear_ceiling'])
                lines.append(f"            # higher_tf_rsi_regime 상위 봉 RSI bull/bear regime 계산")
                lines.append(f"            session_key = bar.EndTime.date()")
                lines.append(f"            if self.indicators[symbol]['{alias}__session'] != session_key:")
                lines.append(f"                self.indicators[symbol]['{alias}__session'] = session_key")
                lines.append(f"                self.indicators[symbol]['{alias}__count'] = 0")
                lines.append(f"            self.indicators[symbol]['{alias}__count'] += 1")
                lines.append(f"            if self.indicators[symbol]['{alias}__count'] >= {group_bars}:")
                lines.append(f"                higher_rsi = self.indicators[symbol]['{alias}__rsi_indicator']")
                lines.append(f"                rsi_buf = self.indicators[symbol]['{alias}__rsi_values']")
                lines.append(f"                higher_rsi.Update(IndicatorDataPoint(bar.EndTime, price))")
                lines.append(f"                if higher_rsi.IsReady:")
                lines.append(f"                    rsi_buf.append(float(higher_rsi.Current.Value))")
                lines.append(f"                    if len(rsi_buf) > {lookback}: rsi_buf.pop(0)")
                lines.append(f"                if len(rsi_buf) >= {lookback}:")
                lines.append(f"                    self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                        'bull': 1.0 if min(rsi_buf) >= {bull_floor} else 0.0,")
                lines.append(f"                        'bear': 1.0 if max(rsi_buf) <= {bear_ceiling} else 0.0,")
                lines.append(f"                    }}")
                lines.append(f"                else:")
                lines.append(
                    f"                    self.indicators[symbol]['{alias}'] = "
                    "{'bull': float('nan'), 'bear': float('nan')}"
                )
                lines.append(f"                self.indicators[symbol]['{alias}__count'] = 0")

            elif ind.id == "returns":
                lines.append(f"            # returns N일 수익률 계산")
                lines.append(f"            {alias}_roc_val = self.indicators[symbol]['{alias}_roc'].Current.Value")
                lines.append(f"            self.indicators[symbol]['{alias}'] = {alias}_roc_val * 100")

            elif ind.id == "highest_high":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                window = lookback + offset
                lines.append(f"            # highest_high 최근 완료 봉 최고가 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window}:")
                lines.append(f"                ref_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                self.indicators[symbol]['{alias}'] = max(ref_slice)")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "lowest_low":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                window = lookback + offset
                lines.append(f"            # lowest_low 최근 완료 봉 최저가 계산")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            if len(lows_buf) > {window}: lows_buf.pop(0)")
                lines.append(f"            if len(lows_buf) >= {window}:")
                lines.append(f"                ref_slice = lows_buf[-{window}:-{offset}]")
                lines.append(f"                self.indicators[symbol]['{alias}'] = min(ref_slice)")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "high_pullback_level":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                pullback_pct = ind.params['pullback_pct']
                window = lookback + offset
                lines.append(f"            # high_pullback_level 최근 최고가 하락 트리거 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window}:")
                lines.append(f"                ref_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                ref_high = max(ref_slice)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = ref_high * (1 - ({pullback_pct} / 100.0))")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "low_rebound_level":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                rebound_pct = ind.params['rebound_pct']
                window = lookback + offset
                lines.append(f"            # low_rebound_level 최근 최저가 상승 트리거 계산")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            if len(lows_buf) > {window}: lows_buf.pop(0)")
                lines.append(f"            if len(lows_buf) >= {window}:")
                lines.append(f"                ref_slice = lows_buf[-{window}:-{offset}]")
                lines.append(f"                ref_low = min(ref_slice)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = ref_low * (1 + ({rebound_pct} / 100.0))")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "high_breakout_level":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                breakout_pct = ind.params['breakout_pct']
                window = lookback + offset
                lines.append(f"            # high_breakout_level 직전 최고가 돌파 진입선 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window}:")
                lines.append(f"                ref_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                ref_high = max(ref_slice)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = ref_high * (1 + ({breakout_pct} / 100.0))")
                lines.append(f"            else:")
                lines.append(f"                self.indicators[symbol]['{alias}'] = float('nan')")

            elif ind.id == "ma_gap_pct":
                fast_period = max(int(ind.params['fast_period']), 1)
                slow_period = max(int(ind.params['slow_period']), 1)
                lookback = max(int(ind.params['lookback_bars']), 1)
                window = max(fast_period, slow_period)
                lines.append(f"            # ma_gap_pct 두 SMA 이격률과 최근 N봉 변화량 계산")
                lines.append(f"            ma_gap_closes = self.indicators[symbol]['{alias}__closes']")
                lines.append(f"            ma_gap_closes.append(float(bar.Close))")
                lines.append(f"            if len(ma_gap_closes) > {window}: ma_gap_closes.pop(0)")
                lines.append(f"            ma_gap_value = float('nan')")
                lines.append(f"            if len(ma_gap_closes) >= {fast_period} and len(ma_gap_closes) >= {slow_period}:")
                lines.append(f"                ma_fast = sum(ma_gap_closes[-{fast_period}:]) / {fast_period}.0")
                lines.append(f"                ma_slow = sum(ma_gap_closes[-{slow_period}:]) / {slow_period}.0")
                lines.append(f"                if math.isfinite(ma_fast) and math.isfinite(ma_slow) and ma_slow != 0:")
                lines.append(f"                    ma_gap_value = (abs(ma_fast - ma_slow) / abs(ma_slow)) * 100.0")
                lines.append(f"            ma_gap_history = self.indicators[symbol]['{alias}__gaps']")
                lines.append(f"            ma_gap_history.append(ma_gap_value)")
                lines.append(f"            if len(ma_gap_history) > {lookback + 1}: ma_gap_history.pop(0)")
                lines.append(f"            ma_gap_change = float('nan')")
                lines.append(f"            if len(ma_gap_history) >= {lookback + 1}:")
                lines.append(f"                ma_gap_previous = ma_gap_history[-{lookback + 1}]")
                lines.append(f"                if math.isfinite(ma_gap_value) and math.isfinite(ma_gap_previous):")
                lines.append(f"                    ma_gap_change = ma_gap_value - ma_gap_previous")
                lines.append(f"            self.indicators[symbol]['{alias}'] = {{'gap_pct': ma_gap_value, 'change_pct': ma_gap_change}}")

            elif ind.id == "price_source":
                lines.append(f"            # price_source 현재 봉의 OHLCV 필드 노출")
                lines.append(f"            self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                'close': float(bar.Close),")
                lines.append(f"                'open': float(bar.Open),")
                lines.append(f"                'high': float(bar.High),")
                lines.append(f"                'low': float(bar.Low),")
                lines.append(f"                'volume': float(bar.Volume),")
                lines.append(f"                'change': float(bar.Close) - float(bar.Open),")
                lines.append(f"            }}")

            elif ind.id in {"foreign_net_buy", "inst_net_buy", "retail_net_buy"}:
                lines.append(f"            # {ind.id}: LEAN 에는 투자자 수급 원천이 없어 NaN 유지")

            elif ind.id == "recent_extrema_band":
                lookback = ind.params['lookback_bars']
                offset = max(ind.params['offset_bars'], 1)
                anchor_side = ind.params['anchor_side']
                anchor_percent = float(ind.params['anchor_percent'])
                other_side_mode = ind.params['other_side_mode']
                other_side_percent = float(ind.params['other_side_percent'])
                other_side_ratio = float(ind.params['other_side_ratio'])
                derived_other_pct = anchor_percent * other_side_ratio if other_side_mode == "ratio" else other_side_percent
                high_trigger_pct = anchor_percent if anchor_side == "high" else derived_other_pct
                low_trigger_pct = anchor_percent if anchor_side == "low" else derived_other_pct
                window = lookback + offset
                lines.append(f"            # recent_extrema_band 최근 고저점 기준 트리거 계산")
                lines.append(f"            highs_buf = self.indicators[symbol]['{alias}__highs']")
                lines.append(f"            lows_buf = self.indicators[symbol]['{alias}__lows']")
                lines.append(f"            highs_buf.append(float(bar.High))")
                lines.append(f"            lows_buf.append(float(bar.Low))")
                lines.append(f"            if len(highs_buf) > {window}: highs_buf.pop(0)")
                lines.append(f"            if len(lows_buf) > {window}: lows_buf.pop(0)")
                lines.append(f"            if len(highs_buf) >= {window} and len(lows_buf) >= {window}:")
                lines.append(f"                high_slice = highs_buf[-{window}:-{offset}]")
                lines.append(f"                low_slice = lows_buf[-{window}:-{offset}]")
                lines.append(f"                ref_high = max(high_slice)")
                lines.append(f"                ref_low = min(low_slice)")
                lines.append(f"                self.indicators[symbol]['{alias}'] = {{")
                lines.append(f"                    'high_ref': ref_high,")
                lines.append(f"                    'low_ref': ref_low,")
                lines.append(f"                    'high_trigger': ref_high * (1 - ({high_trigger_pct} / 100.0)),")
                lines.append(f"                    'low_trigger': ref_low * (1 + ({low_trigger_pct} / 100.0)),")
                lines.append(f"                }}")
                lines.append(f"            else:")
                lines.append(
                    f"                self.indicators[symbol]['{alias}'] = "
                    "{'high_ref': float('nan'), 'low_ref': float('nan'), 'high_trigger': float('nan'), 'low_trigger': float('nan')}"
                )

        if custom_indicators:
            lines.append(f"            self.prev_values[symbol]['__custom_price_{series_key}'] = price")
            lines.append("")
        
        if updates_only:
            return "\n".join(lines)
        if not include_updates:
            lines = []

        # 조건에서 사용되는 모든 지표+output 조합 수집
        all_outputs = self._collect_all_indicator_outputs()
        
        for alias, output in all_outputs:
            # 변수명: alias + output (예: macd_value, macd_signal)
            # alias에 괄호 등 특수문자가 있을 수 있으므로 Python 식별자로 정규화
            raw_var = f"{alias}_{output}" if output != "value" else alias
            var_name = self._sanitize_var_name(raw_var)

            # 이미 생성된 변수 건너뛰기
            if var_name in generated_values:
                continue
            generated_values.add(var_name)

            # alias로 지표 ID 찾기
            ind_schema = self._indicator_map.get(alias)
            if ind_schema is None:
                # 지표 맵에 없으면 alias를 ID로 사용
                indicator_id = alias
            else:
                indicator_id = ind_schema.id

            # 커스텀 지표는 저장된 값 직접 사용
            if indicator_id in custom_ids:
                if indicator_id in DICT_CUSTOM_INDICATOR_IDS:
                    lines.append(f"            {var_name} = {self._indicator_value_expr(alias, output)}")
                else:
                    lines.append(f"            {var_name} = self.indicators[symbol]['{alias}']")
                continue

            # 지표 정보 가져오기
            indicator_info = get_indicator_info(indicator_id)
            if indicator_info is None:
                lines.append(f"            {var_name} = self.indicators[symbol]['{alias}'].Current.Value")
                continue

            if indicator_id == "supertrend" and output == "direction":
                # +1.0 above / -1.0 below the SuperTrend line; previous direction on a tie.
                close_code = self._get_indicator_code("close", "value", series_key)[0]
                st_ref = f"self.indicators[symbol]['{alias}']"
                dir_ref = f"self.indicators[symbol]['{alias}__dir']"
                lines.append(f"            if {st_ref}.IsReady:")
                lines.append(f"                st_val = {st_ref}.Current.Value")
                lines.append(f"                st_close = {close_code}")
                lines.append(f"                st_prev = {dir_ref} if '{alias}__dir' in self.indicators[symbol] else 1.0")
                lines.append(f"                {dir_ref} = 1.0 if st_close > st_val else (-1.0 if st_close < st_val else st_prev)")
                lines.append(f"                {var_name} = {dir_ref}")
                lines.append(f"            else:")
                lines.append(f"                {var_name} = float('nan')")
                continue

            # 출력값 템플릿
            if indicator_info.outputs and output in indicator_info.outputs:
                value_template = indicator_info.outputs[output]
            elif indicator_info.value_template:
                value_template = indicator_info.value_template
            else:
                value_template = "{name}.Current.Value"

            value_code = value_template.replace("{name}", f"self.indicators[symbol]['{alias}']")
            if alias in self._forming_aliases():
                value_code = f"({value_code} if getattr(self.indicators[symbol]['{alias}'], 'IsReady', True) else float('nan'))"
            lines.append(f"            {var_name} = {value_code}")
        
        return "\n".join(lines)
    
    @staticmethod
    def _custom_output_key(indicator_id: str, output: str) -> str:
        """커스텀 dict 지표의 저장 키. `value`/생략은 그 지표의 기본 출력 키다."""
        resolved = (output or "value").strip() or "value"
        resolved = CUSTOM_OUTPUT_ALIASES.get(indicator_id, {}).get(resolved, resolved)
        if resolved == "value":
            return DICT_CUSTOM_INDICATOR_IDS.get(indicator_id, "value")
        return resolved

    def _indicator_value_expr(self, alias: str, output: str) -> str:
        """지표 alias+output → 현재값을 읽는 Lean 표현식."""
        ind_schema = self._indicator_map.get(alias)
        indicator_id = alias if ind_schema is None else ind_schema.id
        if indicator_id in DICT_CUSTOM_INDICATOR_IDS:
            resolved = self._custom_output_key(indicator_id, output)
            return f"self.indicators[symbol]['{alias}'].get('{resolved}', float('nan'))"
        if indicator_id in CUSTOM_INDICATOR_IDS:
            return f"self.indicators[symbol].get('{alias}', float('nan'))"
        indicator_info = get_indicator_info(indicator_id)
        if indicator_info is None:
            return f"self.indicators[symbol]['{alias}'].Current.Value"
        if indicator_id == "supertrend" and output == "direction":
            return f"self.indicators[symbol].get('{alias}__dir', float('nan'))"
        if indicator_info.outputs and output in indicator_info.outputs:
            value_template = indicator_info.outputs[output]
        elif indicator_info.value_template:
            value_template = indicator_info.value_template
        else:
            value_template = "{name}.Current.Value"
        return value_template.replace("{name}", f"self.indicators[symbol]['{alias}']")

    def _collect_series_price_vars(self) -> dict[str, dict[str, str]]:
        """계열키 → {변수명: 읽기 코드}. 조건이 쓰는 **계열 가격 필드**만.

        `close`/`high` 같은 가격은 지표가 아니라 봉에서 직접 읽으므로
        `_alias_series` 에 잡히지 않는다. 교차(cross) 판정이 직전값을 쓰므로
        이것들도 계열 주기로 `prev_values` 를 남겨야 한다.
        """
        out: dict[str, dict[str, str]] = {key: {} for key in self._series_defs}

        def walk(cond) -> None:
            if isinstance(cond, CompositeConditionSchema):
                for sub in cond.conditions:
                    walk(sub)
                return
            if not isinstance(cond, ConditionSchema):
                return
            key = self._condition_series_key(cond)
            if not key:
                return
            for alias, output in (
                (cond.indicator, cond.indicator_output or "value"),
                (cond.compare_to, cond.compare_output or "value"),
            ):
                if alias is None or (alias not in PRICE_FIELDS and alias != "price"):
                    continue
                code, var = self._get_indicator_code(alias, output, key)
                out[key][var] = code

        for root in (self.schema.entry, self.schema.exit, getattr(self.schema, "trading", None)):
            if root is not None:
                walk(root)
        return out

    def _generate_series_blocks(self) -> str:
        """보조 계열 갱신 블록. 주 봉 루프보다 **먼저** 돈다.

        일봉 봉은 그날이 끝난 뒤(EndTime)에 배달되므로 같은 날 장중 봉보다
        앞서 오지 않는다 — 순서를 앞에 둬도 미래참조가 되지 않는다.

        지표 갱신·값 추출·`prev_values` 를 **여기서만** 한다. 주 봉에서 함께
        갱신하면 일봉 이평이 15분마다 한 칸씩 나아가고, 직전값도 15분 전 값이
        되어 "일봉 골든크로스" 가 하루에 26번 잡힌다.
        """
        if not self._series_defs:
            return ""

        all_outputs = self._collect_all_indicator_outputs()
        price_vars = self._collect_series_price_vars()
        blocks = []

        for key, meta in sorted(self._series_defs.items()):
            tradebar_aliases, decimal_aliases = self._get_tradebar_indicator_aliases(key)
            update = self._generate_indicator_update_code(
                tradebar_aliases,
                decimal_aliases,
                bar_var="sbar",
                price_var="sprice",
                tradebar_var="strade_bar",
                indent=" " * 16,
                force_tradebar=any(self._alias_series.get(alias) == key for alias in self._candlestick_map),
                series_key=key,
            )
            pattern_update = "\n".join(
                f"                self.candlesticks[symbol]['{alias}'].Update(strade_bar)"
                for alias in self._candlestick_map if self._alias_series.get(alias) == key
            )

            prev_lines = []
            seen: set[str] = set()
            for var, code in sorted(price_vars.get(key, {}).items()):
                prev_lines.append(f"                self.prev_values[symbol]['{var}'] = {code}")
                seen.add(var)
            for alias, output in sorted(all_outputs):
                if self._alias_series.get(alias) != key:
                    continue
                raw_var = f"{alias}_{output}" if output != "value" else alias
                var = self._sanitize_var_name(raw_var)
                if var in seen:
                    continue
                seen.add(var)
                prev_lines.append(
                    f"                if getattr(self.indicators[symbol].get('{alias}'), 'IsReady', True):\n"
                    f"                    self.prev_values[symbol]['{var}'] = "
                    f"{self._indicator_value_expr(alias, output)}"
                )

            # 계열 지표 이력도 **여기서만** 쌓는다. 주 봉에서 쌓으면
            # "3일 전 일봉"이 실제로는 45분 전 값이 된다.
            custom = self._generate_indicator_values(key, updates_only=True)
            custom = re.sub(r"\bbar\b", "sbar", custom)
            custom = re.sub(r"\bprice\b", "sprice", custom)
            custom = "\n".join('    ' + line for line in custom.splitlines())
            deferred_parts: list[str] = []
            direction_lines = self._generate_source_parent_direction_lines(
                key, "sbar", "sprice", " " * 16
            )
            if direction_lines:
                deferred_parts.append("                # source 부모 supertrend.direction 현재 봉 계산")
                deferred_parts.extend(direction_lines)
            late_source_lines = self._generate_source_update_lines(
                key, "sbar", " " * 16, late=True
            )
            if late_source_lines:
                deferred_parts.append("                # source 입력 지표 업데이트 (커스텀·슈퍼트렌드 부모, 현재 봉)")
                deferred_parts.extend(late_source_lines)
            deferred = "\n".join(deferred_parts)
            history_append = self._generate_history_appends(key, " " * 16)
            for alias, output in all_outputs:
                if self._alias_series.get(alias) == key:
                    _, var = self._get_indicator_code(alias, output, key)
                    history_append = re.sub(r"(?<=, )" + re.escape(var) + r"(?=\))",
                                            lambda _: self._indicator_value_expr(alias, output), history_append)
            before = "\n".join(prev_lines)
            body = "\n".join(part for part in [update, pattern_update, custom, deferred, history_append] if part.strip())
            blocks.append(f'''
            # --- 계열 {meta["target"]} {meta["timeframe"]} ---
            series_symbol = self.series_symbols[symbol].get("{key}")
            if series_symbol is not None and data.ContainsKey(series_symbol):
                sbar = data[series_symbol]
                sprice = sbar.Close
                if hasattr(self, '_forming_closed'):
                    self._forming_closed.setdefault(symbol, {{}}).setdefault("{key}", []).append(sbar)
                if "{key}" in self.series_px[symbol]:
{chr(10).join('    ' + line for line in before.splitlines()) or '                    pass'}
                self.series_px[symbol]["{key}"] = {{
                    "Open": sbar.Open, "High": sbar.High, "Low": sbar.Low,
                    "Close": sbar.Close, "Volume": sbar.Volume,
                }}
{body}''')

        return f'''
        # === 보조 계열 갱신 (주 봉보다 먼저) ===
        for symbol in self.symbols:
{"".join(blocks)}
'''

    def _forming_scopes(self):
        return {self._series_key(target, self._effective_tf(tf))
                for (target, tf), kinds in collect_series_references(self.schema).items()
                if 'forming' in kinds and (target, self._effective_tf(tf)) != ('self', self._normalize_tf(self.config.interval))}

    def _forming_aliases(self):
        scopes = self._forming_scopes()
        return {alias for alias, key in self._alias_series.items() if key in scopes}

    def _generate_forming_condition(self, cond, name):
        key = self._series_key(cond.series_target or 'self', self._effective_tf(cond.series_timeframe or 'context'))
        closed = cond.model_copy(update={'candle_reference': 'last_closed'})
        if key not in self._series_defs:
            # Rust keeps the primary source's current received bar for forming.
            return self._generate_single_condition(closed, name)
        expression = self._generate_single_condition(closed, name)
        sk = self._condition_series_key(closed)
        # Replace only this source. Other indicator aliases retain their own
        # closed values; no peer may borrow the left forming price.
        for field in ('close', 'open', 'high', 'low', 'volume'):
            old, _ = self._get_indicator_code(field, 'value', sk)
            expression = expression.replace(old, f"forming_row.{field.title()}")
        outputs = [(alias, output) for alias, output in self._collect_all_indicator_outputs()
                   if self._alias_series.get(alias) == sk]
        import ast
        replacements = {self._get_indicator_code(a, o, sk)[0]:
                        f"forming_values.get({self._get_indicator_code(a, o, sk)[0]!r}, float('nan'))"
                        for a, o in outputs}
        class ReplaceValues(ast.NodeTransformer):
            def visit_Name(self, node):
                if isinstance(node.ctx, ast.Load) and node.id in replacements:
                    return ast.copy_location(ast.parse(replacements[node.id], mode='eval').body, node)
                return node
        expression = ast.unparse(ReplaceValues().visit(ast.parse(textwrap.dedent(expression))))
        expression = expression.replace('self.prev_values[symbol]', 'forming_previous')
        if cond.is_candlestick_condition():
            alias = cond.candlestick
            expression = expression.replace(f"self.candlesticks[symbol]['{alias}'].IsReady", f"math.isfinite(forming_values.get('{alias}_signal', float('nan')))")
            expression = re.sub(r'\b' + re.escape(alias + '_signal') + r'\b(?= >| <| !=| is)', f"forming_values.get('{alias}_signal', float('nan'))", expression)
        body = textwrap.indent(textwrap.dedent(expression), ' ' * 16)
        helper = f"self._forming_values_{key}(symbol, forming_row)" if key in self._series_defs else "({}, {})"
        return f'''            forming_row = self._forming_row(symbol, {key!r}, bar.Time, {name!r})
            {name}_signal = False
            if forming_row is not None:
                forming_values, forming_previous = {helper}
{body}'''

    def _generate_forming_helpers(self):
        if not self._forming_scopes():
            return ''
        helpers = ['''
    def _forming_row(self, symbol, key, stamp, node):
        import csv
        from types import SimpleNamespace
        cache_key = (symbol, key)
        if cache_key not in self._forming_inputs:
            rows = {}
            path = f"/Data/auxiliary/{key}/{symbol.Value.lower()}.forming.csv"
            with open(path) as stream:
                for cols in csv.reader(stream):
                    at = datetime.strptime(cols[0], "%Y%m%d %H:%M:%S")
                    rows[at] = SimpleNamespace(Time=at, **dict(zip(
                        ('Open', 'High', 'Low', 'Close', 'Volume'), map(float, cols[1:]))))
            self._forming_inputs[cache_key] = rows
        row = self._forming_inputs[cache_key].get(stamp)
        if row is None:
            self._forming_missing.add((symbol, node, stamp))
        return row
''']
        # Reuse the existing LEAN indicator calculation on closed rows + ONE
        # current aggregate. Rebuild local calculation state so intermediate
        # forming samples never become additional closed indicator bars.
        import copy
        for key in sorted(self._forming_scopes() & self._series_defs.keys()):
            scoped = copy.copy(self)
            aliases = {a for a, k in self._alias_series.items() if k == key}
            scoped.schema = self.schema.model_copy(deep=True)
            scoped.schema.indicators = [i for i in self.schema.indicators if (i.alias or i.id) in aliases]
            scoped.schema.candlesticks = [c for c in self.schema.candlesticks if (c.alias or c.id) in aliases]
            scoped._unique_indicators = [i for i in self._unique_indicators if (i.alias or i.id) in aliases]
            outputs = [(a, o) for a, o in self._collect_all_indicator_outputs() if a in aliases]
            scoped._collect_all_indicator_outputs = lambda: outputs
            init = scoped._generate_indicator_init()[0] + '\n' + scoped._generate_candlestick_init()[0]
            # These legacy custom helpers must also be independent of automatic
            # subscriptions while evaluating the temporary aggregate.
            init = re.sub(r'self.SMA\(symbol, ([^)]+)\)', r'SimpleMovingAverage(\1)', init)
            init = re.sub(r'self.RSI\(symbol, ([^)]+)\)', r'RelativeStrengthIndex(\1, MovingAverageType.Wilders)', init)
            tb, dec = scoped._get_tradebar_indicator_aliases(key)
            update = scoped._generate_indicator_update_code(tb, dec, force_tradebar=bool(scoped.schema.candlesticks), series_key=key)
            patterns = '\n'.join(f"            self.candlesticks[symbol]['{c.alias or c.id}'].Update(trade_bar)" for c in scoped.schema.candlesticks)
            custom_updates = scoped._generate_indicator_values(key, updates_only=True)
            deferred_parts = []
            direction_lines = scoped._generate_source_parent_direction_lines(key, "bar", "price", " " * 12)
            if direction_lines:
                deferred_parts.append("            # source 부모 supertrend.direction 현재 봉 계산")
                deferred_parts.extend(direction_lines)
            late_source_lines = scoped._generate_source_update_lines(key, "bar", " " * 12, late=True)
            if late_source_lines:
                deferred_parts.append("            # source 입력 지표 업데이트 (커스텀·슈퍼트렌드 부모, 현재 봉)")
                deferred_parts.extend(late_source_lines)
            deferred = "\n".join(deferred_parts)
            values = scoped._generate_indicator_values(key, include_updates=False)
            entries = [f"{scoped._get_indicator_code(a, o, key)[1]!r}: {scoped._get_indicator_code(a, o, key)[0]}" for a, o in outputs]
            entries += [f"{(c.alias or c.id) + '_signal'!r}: self.candlesticks[symbol]['{c.alias or c.id}'].Current.Value if self.candlesticks[symbol]['{c.alias or c.id}'].IsReady else float('nan')" for c in scoped.schema.candlesticks]
            entries += [f"{v!r}: float(bar.{f})" for f, v in ((f.title(), ('price' if f == 'close' else f) + '_' + key) for f in ('close', 'open', 'high', 'low', 'volume'))]
            ready = '\n'.join(f"            if not getattr(self.indicators[symbol].get({a!r}), 'IsReady', True):\n                {scoped._get_indicator_code(a, o, key)[0]} = float('nan')" for a, o in outputs)
            extract = '\n'.join(part for part in (update, patterns, custom_updates, deferred, values, ready, '            current = {' + ', '.join(entries) + '}', "            self.prev_values[symbol]['price'] = price") if part.strip())
            init = textwrap.indent(textwrap.dedent(init), ' ' * 12)
            extract = textwrap.indent(textwrap.dedent(extract), ' ' * 16)
            helpers.append(f'''
    def _forming_values_{key}(self, symbol, row):
        saved = (self.indicators[symbol], self.prev_values[symbol], self.candlesticks.get(symbol))
        self.indicators[symbol], self.prev_values[symbol], self.candlesticks[symbol] = {{}}, {{}}, {{}}
        symbol_str = symbol.Value
        saved_benchmark = getattr(self, 'benchmark_latest', {{}})
        try:
{init or '            pass'}
            current, previous = {{}}, {{}}
            rows = [b for b in self._forming_closed.get(symbol, {{}}).get({key!r}, []) if b.Time < row.Time]
            for bar in rows + [row]:
                previous = current
                price = float(bar.Close)
                self.benchmark_latest = {{t: (bar.Time, h[bar.Time]) for t, h in getattr(self, '_forming_benchmarks', {{}}).items() if bar.Time in h}}
{extract}
            return current, previous
        finally:
            self.indicators[symbol], self.prev_values[symbol], self.candlesticks[symbol] = saved
            self.benchmark_latest = saved_benchmark
''')
        return ''.join(helpers)

    def _generate_series_ready_check(self) -> str:
        # Preserve ordinary closed readiness; a forming source is evaluated per
        # node and may run before the first upper closed bar arrives.
        keys = sorted(self._series_defs.keys() - self._forming_scopes())
        if not keys:
            return "            series_ready = True\n"
        return f"            series_ready = not any(k not in self.series_px[symbol] for k in {keys!r})\n"

    def _generate_priority_exit_helper(self) -> str:
        policy = self.schema.risk.policy if self.schema.risk else {}
        zone = "America/New_York" if self.config.market == "us" else "Asia/Seoul"
        return f'''
    def _priority_exit_reason(self, holdings, price, stamp):
        if holdings <= 0 or not math.isfinite(price) or price <= 0:
            return None
        stop = {policy.get("protective_stop_price")!r}
        target = {policy.get("protective_take_profit_price")!r}
        if stop is not None and math.isfinite(stop) and stop > 0 and price <= stop:
            return "보호 손절가 도달"
        if target is not None and math.isfinite(target) and target > 0 and price >= target:
            return "보호 익절가 도달"
        if stamp.tzinfo is not None:
            stamp = stamp.astimezone(ZoneInfo({zone!r}))
        force = {policy.get("force_exit")!r}
        if force is not None and stamp.hour * 60 + stamp.minute >= force:
            return "FORCE_SELL"
        return None
'''

    def _generate_prev_update(self) -> str:
        """이전값 업데이트 코드 생성

        조건에서 사용되는 모든 지표+output 조합에 대해 이전값 업데이트.
        """
        lines = ["            self.prev_values[symbol]['price'] = price"]
        lines.extend(f"            self.prev_values[symbol]['{field}'] = bar.{field.title()}" for field in ("open", "high", "low", "volume"))
        generated_values = set()

        # 조건에서 사용되는 모든 지표+output 조합 수집
        all_outputs = self._collect_all_indicator_outputs()

        for alias, output in all_outputs:
            # 보조 계열 지표의 직전값은 **그 계열 블록**에서 남긴다. 여기서
            # 함께 남기면 일봉 직전값이 15분 전 값이 되어 교차가 뭉개진다.
            if alias in self._alias_series:
                continue
            raw_var = f"{alias}_{output}" if output != "value" else alias
            var_name = self._sanitize_var_name(raw_var)

            if var_name in generated_values:
                continue
            generated_values.add(var_name)

            # 준비된 지표만 직전값을 남긴다 — 준비 전 초기값(0.0·부분 평균)이 직전값이
            # 되면 첫 준비 봉에서 가짜 교차가 생긴다.
            lines.append(f"            if {self._alias_ready_expr(alias)}:")
            lines.append(f"                self.prev_values[symbol]['{var_name}'] = {var_name}")

        return "\n".join(lines)
    
    def _generate_condition(
        self,
        condition: Union[ConditionSchema, CompositeConditionSchema],
        name: str,
    ) -> str:
        """조건 코드 생성 - 스키마 기반
        
        ConditionSchema/CompositeConditionSchema를 직접 사용합니다.
        """
        if isinstance(condition, CompositeConditionSchema):
            return self._generate_composite_condition(condition, name)
        
        # 단일 조건
        return self._generate_single_condition(condition, name)
    
    def _generate_single_condition(self, cond: ConditionSchema, name: str) -> str:
        """단일 조건 코드 생성"""
        if getattr(cond, "is_empty", False):
            # 조건이 없으면 발동하지 않는다. exit 이 비어 있으면 청산은
            # 손절·익절·트레일링(risk)만 담당한다 — Rust 와 같은 해석이다.
            return f"            {name}_signal = False  # 조건 없음"
        if cond.candle_reference == 'forming':
            return self._generate_forming_condition(cond, name)
        # 캔들스틱 조건 처리
        if cond.is_candlestick_condition():
            return self._generate_candlestick_condition(cond, name)

        if cond.operator == OperatorType.CROSS_ABOVE:
            return self._generate_cross_above(cond, name)
        elif cond.operator == OperatorType.CROSS_BELOW:
            return self._generate_cross_below(cond, name)
        else:
            return self._generate_comparison(cond, name)

    def _generate_candlestick_condition(self, cond: ConditionSchema, name: str) -> str:
        """캔들스틱 조건 코드 생성

        캔들스틱 신호:
        - bullish: signal > 0 (상승 패턴)
        - bearish: signal < 0 (하락 패턴)
        - detected: signal != 0 (패턴 감지됨)
        """
        alias = cond.candlestick
        signal_type = cond.signal or "detected"

        if alias not in self._candlestick_map:
            raise ValueError(f"CANDLESTICK_UNKNOWN: {alias}")
        self._condition_series_key(cond)  # validates the same scope/reference as indicators
        offset = self._condition_offset(cond)
        signal_var = (f"self._bar_ago(symbol, '{alias}_signal', {offset + 1})"
                      if offset else f"{alias}_signal")
        guard = f"self.candlesticks[symbol]['{alias}'].IsReady and {signal_var} is not None and "

        if signal_type == "bullish":
            return f"            {name}_signal = {guard}{signal_var} > 0  # 캔들스틱 상승 신호"
        elif signal_type == "bearish":
            return f"            {name}_signal = {guard}{signal_var} < 0  # 캔들스틱 하락 신호"
        else:  # detected
            return f"            {name}_signal = {guard}{signal_var} != 0  # 캔들스틱 패턴 감지"
    
    def _generate_cross_above(self, cond: ConditionSchema, name: str) -> str:
        return self._generate_cross(cond, name, above=True)

    def _generate_cross_below(self, cond: ConditionSchema, name: str) -> str:
        return self._generate_cross(cond, name, above=False)

    @staticmethod
    def _finite_guard(*values: str) -> str:
        return " and ".join(f"math.isfinite({v})" if v.replace('.', '', 1).replace('-', '', 1).isdigit()
                            else f"({v} is not None and math.isfinite({v}))" for v in values)

    def _generate_cross(self, cond: ConditionSchema, name: str, *, above: bool) -> str:
        sk = self._condition_series_key(cond)
        offset = self._condition_offset(cond)
        if offset:
            return self._generate_offset_cross(cond, name, sk, offset, above=above)
        left, left_var = self._get_indicator_code(cond.indicator, cond.indicator_output, sk)
        prev_left = f"self.prev_values[symbol].get('{left_var}')"
        if cond.value is not None:
            right = prev_right = str(cond.value)
        else:
            right, right_var = self._get_indicator_code(cond.compare_to, cond.compare_output, sk)
            prev_right = f"self.prev_values[symbol].get('{right_var}')"
        guard = self._finite_guard(left, prev_left, right, prev_right)
        right, prev_right = self._scale_expr(right, cond), self._scale_expr(prev_right, cond)
        prev_op, now_op = ("<=", ">") if above else (">=", "<")
        return (f"            {name}_signal = {guard} and "
                f"{self._finite_guard(right, prev_right)} and "
                f"{prev_left} {prev_op} {prev_right} and {left} {now_op} {right}")

    def _comparison_expr(self, left: str, right: str, cond: ConditionSchema) -> str:
        if cond.operator == OperatorType.EQUAL:
            return f"abs({left} - {right}) < 1e-9"
        if cond.operator == OperatorType.NOT_EQUAL:
            return f"abs({left} - {right}) >= 1e-9"
        return f"{left} {self._COMPARISON_OPS[cond.operator]} {right}"

    def _generate_comparison(self, cond: ConditionSchema, name: str) -> str:
        sk = self._condition_series_key(cond)
        offset = self._condition_offset(cond)
        if offset:
            return self._generate_offset_comparison(cond, name, sk, offset)
        left, _ = self._get_indicator_code(cond.indicator, cond.indicator_output, sk)
        right = str(cond.value) if cond.value is not None else self._get_indicator_code(cond.compare_to, cond.compare_output, sk)[0]
        guard = self._finite_guard(left, right)
        right = self._scale_expr(right, cond)
        return f"            {name}_signal = {guard} and {self._finite_guard(right)} and {self._comparison_expr(left, right, cond)}"

    def _generate_composite_condition(
        self,
        cond: CompositeConditionSchema,
        name: str,
    ) -> str:
        """복합 조건 - 스키마 기반"""
        if not cond.conditions:
            return f"            {name}_signal = True"
        
        lines = []
        sub_signals = []
        
        for i, sub_cond in enumerate(cond.conditions):
            sub_name = f"{name}_sub_{i}"
            lines.append(self._generate_condition(sub_cond, sub_name))
            sub_signals.append(f"{sub_name}_signal")
        
        logic_op = " and " if cond.logic == "AND" else " or "
        combined = logic_op.join(sub_signals)
        lines.append(f"            {name}_signal = {combined}")
        
        return "\n".join(lines)
    
    _COMPARISON_OPS = {
        OperatorType.GREATER_THAN: ">",
        OperatorType.LESS_THAN: "<",
        OperatorType.GREATER_EQUAL: ">=",
        OperatorType.LESS_EQUAL: "<=",
        OperatorType.EQUAL: "==",
        OperatorType.NOT_EQUAL: "!=",
        OperatorType.BREAKS: ">",
    }

    def _scale_expr(self, code: str, cond: ConditionSchema) -> str:
        """`compare_scalar` 산술을 offset 값에도 똑같이 적용한다."""
        if cond.compare_scalar is None:
            return code
        op = cond.compare_operation or "mul"
        symbol = {"mul": "*", "div": "/", "add": "+", "sub": "-"}[op]
        return f"({code} {symbol} {cond.compare_scalar})"

    def _generate_offset_comparison(
        self, cond: ConditionSchema, name: str, sk: Optional[str], offset: int
    ) -> str:
        """N봉 전 값으로 비교.

        이력이 모자라면 `_bar_ago` 가 None 을 돌리고 조건은 **거짓**이 된다 —
        Rust 가 `latest.checked_sub(offset)` 실패 시 false 를 내는 것과 같다.
        NaN 비교에 기대지 않고 명시적으로 막는 이유는 `!=` 때문이다: NaN 은
        `!=` 에서 참이 되어 없는 신호가 잡힌다.
        """
        _, left_var = self._get_indicator_code(cond.indicator, cond.indicator_output, sk)
        offset += int(sk is not None)
        lines = [self._offset_operand(name, "l", left_var, offset)[0]]
        guards = [self._finite_guard(f"{name}_l")]

        if cond.value is not None:
            right_expr = str(cond.value)
        elif cond.compare_to is not None:
            _, right_var = self._get_indicator_code(cond.compare_to, cond.compare_output, sk)
            lines.append(self._offset_operand(name, "r", right_var, offset)[0])
            guards.append(self._finite_guard(f"{name}_r"))
            right_expr = f"{name}_r"
        else:
            right_expr = "0"

        right_expr = self._scale_expr(right_expr, cond)
        guards.append(self._finite_guard(right_expr))
        lines.append(
            f"            {name}_signal = {' and '.join(guards)} and {self._comparison_expr(name + '_l', right_expr, cond)}"
        )
        return f"            # {name}: {offset}봉 전 기준 비교\n" + "\n".join(lines)

    def _generate_offset_cross(
        self, cond: ConditionSchema, name: str, sk: Optional[str], offset: int, *, above: bool
    ) -> str:
        """N봉 전 커서에서의 교차.

        Rust 는 커서 `index` 에서 `left[index-1]` 과 비교하므로, **직전**도
        offset 만큼 함께 밀린다(offset+1 봉 전). 여기서 현재 직전값을 쓰면
        교차 판정이 커서와 어긋난다.
        """
        _, left_var = self._get_indicator_code(cond.indicator, cond.indicator_output, sk)
        offset += int(sk is not None)
        lines = [
            self._offset_operand(name, "l", left_var, offset)[0],
            self._offset_operand(name, "pl", left_var, offset + 1)[0],
        ]
        guards = [self._finite_guard(f"{name}_l", f"{name}_pl")]

        if cond.value is not None:
            right_now = right_prev = str(cond.value)
        else:
            _, right_var = self._get_indicator_code(cond.compare_to, cond.compare_output, sk)
            lines.append(self._offset_operand(name, "r", right_var, offset)[0])
            lines.append(self._offset_operand(name, "pr", right_var, offset + 1)[0])
            guards += [self._finite_guard(f"{name}_r", f"{name}_pr")]
            right_now, right_prev = f"{name}_r", f"{name}_pr"

        right_now, right_prev = self._scale_expr(right_now, cond), self._scale_expr(right_prev, cond)
        guards.append(self._finite_guard(right_now, right_prev))
        prev_op, now_op = ("<=", ">") if above else (">=", "<")
        direction = "상향" if above else "하향"
        lines.append(
            f"            {name}_signal = {' and '.join(guards)} and "
            f"{name}_pl {prev_op} {right_prev} and {name}_l {now_op} {right_now}"
        )
        return f"            # {name}: {offset}봉 전 기준 {direction} 돌파\n" + "\n".join(lines)

    _SERIES_PRICE_FIELDS = {
        "close": "Close",
        "price": "Close",
        "open": "Open",
        "high": "High",
        "low": "Low",
        "volume": "Volume",
    }

    def _get_indicator_code(
        self,
        alias: Optional[str],
        output: str = "value",
        series_key: Optional[str] = None,
    ) -> tuple[str, str]:
        """지표 alias와 output으로 Lean 코드 생성

        Args:
            series_key: 보조 계열이면 그 키. 가격 필드는 **그 계열의 마지막
                봉**에서 읽어야 한다 — `close` 를 주 봉의 `price` 로 두면
                "코스피 일봉 종가" 라 적어놓고 종목 15분봉 종가를 비교한다.

        Returns:
            (code, var_name) - Lean 코드와 변수명

        Examples:
            ("close", "value") → ("price", "price")
            ("macd", "value") → ("macd_value", "macd")
            ("macd", "signal") → ("macd_signal", "macd_signal")
            ("bb", "lower") → ("bb_lower", "bb_lower")
        """
        if alias is None:
            alias = "price"

        if alias.startswith("session."):
            return f"self.session_values[symbol]['{alias.split('.', 1)[1]}']", alias

        # 가격 필드 처리
        if alias in PRICE_FIELDS or alias == "price":
            field = self._SERIES_PRICE_FIELDS.get(alias, "Close")
            if series_key:
                # 지표값과 같은 이름공간(prev_values)을 쓰므로 계열을 이름에 박는다.
                var = f"{'price' if field == 'Close' else field.lower()}_{series_key}"
                if series_key in self._forming_scopes():
                    return f"self.series_px[symbol].get('{series_key}', {{}}).get('{field}', float('nan'))", var
                return f"self.series_px[symbol]['{series_key}']['{field}']", var
            if alias == "close" or alias == "price":
                return "price", "price"
            elif alias == "open":
                return "bar.Open", "open"
            elif alias == "high":
                return "bar.High", "high"
            elif alias == "low":
                return "bar.Low", "low"
            elif alias == "volume":
                return "bar.Volume", "volume"

        # 지표 처리 - output 고려
        # alias에 괄호 등 특수문자가 있을 수 있으므로 Python 식별자로 정규화
        raw_var = f"{alias}_{output}" if output != "value" else alias
        var_name = self._sanitize_var_name(raw_var)

        return var_name, var_name
    
    def _generate_sizing_helper(self) -> str:
        """진입 수량 계산기. **Rust `resolve_strategy_sizing` 과 같은 공식이어야 한다.**

            equity_pct  N  →  floor(총자산 × N/100 ÷ 주당비용)
            fixed_cash  V  →  floor(V ÷ 주당비용)
            fixed_qty   V  →  V
            risk_pct    N  →  floor(총자산 × N/100 ÷ (주당비용 × 손절% / 100))

        `주당비용` 은 **체결가 + 수수료**다. 원종가로 재면 그 금액으로 실제로는
        못 산다. 체결가는 슬리피지와 호가 단위를 반영해야 하므로 Rust
        `krx_fill_price` 와 같은 방식으로 예측한다.

        계산값이 0 이면 **진입하지 않는다.** 1주로 올려주면 "자본의 1%만
        넣겠다"는 지시를 어기고 그 이상을 넣게 된다.
        """
        sizing = getattr(self.schema, "position_sizing", None)
        if sizing is None or sizing.normalized_basis is None:
            # 사이징이 없어도 헬퍼는 만든다 — `full`(살 수 있는 만큼 전부).
            #
            # 종전에는 이 경우 `SetHoldings(1/N)` 를 썼는데, LEAN 이 내부
            # 공식(여유자금 유보 포함)으로 수량을 역산해 Rust 의
            # `floor(현금 ÷ 주당비용)` 과 경계에서 ±1주가 갈렸고, 그 1주가
            # 이후 현금 흐름을 미세하게 바꿔 **수익률만 0.n%p 다른** 사례가
            # 계속 남았다(000660 96거래에서 +0.38%p 실측). 두 엔진이 같은
            # 공식으로 수량을 직접 계산하면 이 잔차가 원천적으로 사라진다.
            basis, value = "full", 0.0
        else:
            basis = sizing.normalized_basis
            value = sizing.value
        cap = self.schema.risk.max_position_size if self.schema.risk else None
        cap_code = "" if cap is None else f"        qty = min(qty, math.floor(max(0.0, equity * {cap} - float(self.Portfolio[symbol].Quantity) * price) / unit_cost))\n"
        stop_loss = getattr(self.schema.risk, "stop_loss_pct", None) if self.schema.risk else None
        if basis == "risk_pct" and not stop_loss:
            raise ValueError(
                "risk_pct 진입 크기는 손절(stop_loss)이 있어야 합니다 — "
                "손절폭이 없으면 '얼마를 잃을지'가 정의되지 않습니다."
            )
        if self._multi_symbol:
            # 종목 슬리브 자본 — 첫 종목이 공용 현금을 독식하지 않는다(Rust equal_static).
            cash_expr = "cash = float(self.symbol_cash[symbol])"
            equity_line = "equity = cash + float(self.Portfolio[symbol].Quantity) * price"
        else:
            cash_expr = "cash = float(self.Portfolio.Cash)"
            equity_line = "equity = float(self.Portfolio.TotalPortfolioValue)"
        predict_helper = f'''    def _predict_fill(self, price, symbol):
        meta = self.krx_instruments.get(symbol.Value, {{}})
        return execution_fill_price(price, {self.config.slippage}, True,
                                    self._last_bar_time.strftime("%Y-%m-%d"),
                                    meta.get("market", ""), meta.get("product", ""),
                                    {PROFILES[self.config.market]!r})
'''
        return f'''
    def _entry_quantity(self, symbol, price):
        """전략 기본 진입 크기를 수량으로 환산한다(0 이면 진입 안 함)."""
        fill = self._predict_fill(price, symbol)
        unit_cost = fill * (1 + self._commission(symbol))
        if unit_cost <= 0:
            return 0
        {cash_expr}
        affordable = int(cash // unit_cost)
        if affordable <= 0:
            return 0
        {equity_line}
        basis = "{basis}"
        if basis == "full":
            qty = affordable
        elif basis == "equity_pct":
            qty = math.floor(equity * {value} / 100 / unit_cost)
        elif basis == "cash_pct":
            qty = math.floor(cash * {value} / 100 / unit_cost)
        elif basis == "fixed_cash":
            qty = math.floor({value} / unit_cost)
        elif basis == "fixed_qty":
            qty = math.floor({value})
        else:  # risk_pct
            risk_per_share = unit_cost * {min(100, max(0.01, stop_loss)) if stop_loss else 0} / 100
            if not math.isfinite(risk_per_share) or risk_per_share <= 0:
                return 0
            qty = math.floor(equity * {min(100, max(0, value))} / 100 / risk_per_share)
{cap_code}        if qty < 1:
            return 0
        return int(min(qty, affordable))

{predict_helper}
'''


    def _generate_order_event_handler(self) -> str:
        """실제 체결가로 진입 기준가를 잡는 `OnOrderEvent`.

        종전에는 손절·익절·본전이동의 기준을 **신호 봉의 종가**로 잡았다.
        그런데 "진입가 대비 −2%" 는 **실제로 낸 돈** 기준이어야 한다.
        슬리피지와 수수료를 빼고 재면 손절선이 실제보다 낮아져 한 봉 늦게
        터진다 — 실측으로 정확히 그렇게 갈렸다:

            체결가 372,000 · 수수료 0.015%  →  실매입단가 372,055.8
              손절선 364,614.7  →  12:20 종가 364,500  체결 ✓
            봉 종가 371,500 기준
              손절선 364,070.0  →  12:20 미발동, 12:25 에야 체결 (한 봉 늦음)

        Rust 는 `position_cost / qty`(= 체결가 + 수수료)를 쓴다
        (`backtester/portfolio.rs`). 그쪽이 맞아서 여기를 맞춘다.

        `Portfolio.AveragePrice` 를 쓰는 이유는 **부분 체결** 때문이다. 마지막
        체결가만 잡으면 나눠 체결됐을 때 기준가가 틀어진다.

        추적 손절 고점은 진입 체결가로 시작한다(SPL-S7A L2).
        본전 이동 고점은 별도로 진입 봉 종가에서 시작한다.
        """
        risk = self.schema.risk
        needs_entry_anchor = risk is not None and (
            risk.stop_loss_pct is not None
            or risk.take_profit_pct is not None
            or risk.break_even_pct is not None
            or risk.trailing_stop_pct is not None
        )
        # 다종목은 체결마다 종목 슬리브 현금을 갱신해야 해서 risk 가 없어도 핸들러가 필요하다.
        if not needs_entry_anchor and not self._multi_symbol:
            return ""
        slice_update = ""
        if self._multi_symbol:
            slice_update = '''
        if order_event.Status in (OrderStatus.Filled, OrderStatus.PartiallyFilled) and order_event.Symbol in self.symbol_cash:
            # 매수(+수량)는 대금+수수료만큼, 매도(−수량)는 대금−수수료만큼 슬리브 현금이 변한다.
            fee = float(order_event.OrderFee.Value.Amount)
            self.symbol_cash[order_event.Symbol] -= float(order_event.FillQuantity) * float(order_event.FillPrice) + fee
'''
        if not needs_entry_anchor:
            return f'''
    def OnOrderEvent(self, order_event):
        """체결마다 종목 슬리브 현금을 갱신한다."""{slice_update}'''
        gap_cleanup = (
            "\n        if order_event.Status == OrderStatus.Filled:\n"
            "            self._pending_gap_fill_price.pop(order_event.Symbol, None)"
            if risk.stop_loss_pct is not None else "")
        break_even_cleanup = (
            "\n            self.break_even_high_prices.pop(symbol, None)"
            if risk.break_even_pct is not None else ""
        )
        return f'''
    def OnOrderEvent(self, order_event):
        """체결이 확정된 뒤 진입 기준가를 실매입단가로 기록한다."""{slice_update}{gap_cleanup}
        if order_event.Status != OrderStatus.Filled:
            return
        symbol = order_event.Symbol
        if symbol not in self.indicators:
            return
        holding = self.Portfolio[symbol]
        if holding.Quantity > 0:
            average = float(holding.AveragePrice)
            if average > 0:
                # 수수료까지 얹은 실매입단가. Rust `position_cost / qty` 와 같다.
                if hasattr(self, "entry_prices"):
                    self.entry_prices[symbol] = average * (1 + self._commission(symbol))
                if hasattr(self, "high_prices"):
                    self.high_prices[symbol] = max(self.high_prices.get(symbol, 0), float(order_event.FillPrice))
        else:
            if hasattr(self, "entry_prices"):
                self.entry_prices.pop(symbol, None)
            if hasattr(self, "high_prices"):
                self.high_prices.pop(symbol, None){break_even_cleanup}
'''

    def _generate_risk_management(self) -> tuple:
        """리스크 관리 코드 생성"""
        risk = self.schema.risk
        if risk is None:
            return "", "", ""
        
        init_lines = []
        check_lines = []
        update_lines = []
        
        if risk.stop_loss_pct is not None:
            sl_pct = risk.stop_loss_pct
            # 다종목은 종목 슬리브(현금 + 보유평가) 기준 — Rust `equal_static` 과 같다.
            equity_expr = ("float(self.symbol_cash[symbol]) + float(self.Portfolio[symbol].Quantity) * price"
                           if self._multi_symbol else "float(self.Portfolio.TotalPortfolioValue)")
            init_lines.append("        self.entry_prices = {}")
            if getattr(risk, "stop_loss_basis", "entry_pct") == "equity_pct":
                # 총자본 대비 손절 — 미실현 **손실액**이 자본의 N% 에 닿으면.
                # 종목 비중이 작으면 같은 하락률이어도 안 터진다.
                # Rust `StopLossBasis::EquityPct` 와 같은 식이어야 한다.
                check_lines.append(f'''
            # 손절 체크 (총자본 대비 {sl_pct}%)
            if symbol in self.entry_prices and holdings > 0:
                equity = {equity_expr}
                unrealized_loss = (self.entry_prices[symbol] - price) * holdings
                if equity > 0 and unrealized_loss > 0 and unrealized_loss >= equity * {sl_pct} / 100:
                    stop_loss_hit = True
                    exit_signal = True''')
            else:
                check_lines.append(f'''
            # 손절 체크 (진입가 대비 {sl_pct}%)
            if symbol in self.entry_prices and holdings > 0:
                loss_pct = (price - self.entry_prices[symbol]) / self.entry_prices[symbol] * 100
                if price <= self.entry_prices[symbol] * (1 - {sl_pct} / 100):
                    stop_loss_hit = True
                    exit_signal = True''')
        
        if risk.take_profit_pct is not None:
            tp_pct = risk.take_profit_pct
            if "        self.entry_prices = {}" not in init_lines:
                init_lines.append("        self.entry_prices = {}")
            check_lines.append(f'''
            # 익절 체크 ({tp_pct}%)
            if symbol in self.entry_prices and holdings > 0:
                profit_pct = (price - self.entry_prices[symbol]) / self.entry_prices[symbol] * 100
                if price >= self.entry_prices[symbol] * (1 + {tp_pct} / 100):
                    exit_signal = True''')
        
        if risk.trailing_stop_pct is not None:
            init_lines.append("        self.high_prices = {}")

        if risk.break_even_pct is not None:
            be_pct = risk.break_even_pct
            # 본전 이동 — 고점이 진입가 +N% 에 닿은 뒤 가격이 진입가까지
            # 되돌아오면 청산한다. 이긴 거래를 진 거래로 만들지 않겠다는 규칙.
            #
            # Rust `interpreter.rs::break_even` 와 같은 정의여야 한다:
            #   highest_since_entry >= entry * (1 + pct/100) and close <= entry
            #
            # Rust strategy_peak_price starts at the entry candle CLOSE. It is
            # distinct from the fill-based trailing protection peak (SPL-S7A r1).
            init_lines.append("        self.break_even_high_prices = {}")
            update_lines.append("                self.break_even_high_prices[symbol] = price")
            if "        self.entry_prices = {}" not in init_lines:
                init_lines.append("        self.entry_prices = {}")
            check_lines.append(f'''
            # 본전 이동 체크 ({be_pct}%)
            if symbol in self.entry_prices and symbol in self.break_even_high_prices and holdings > 0:
                self.break_even_high_prices[symbol] = max(self.break_even_high_prices[symbol], price)
                entry_px = self.entry_prices[symbol]
                if self.break_even_high_prices[symbol] >= entry_px * (1 + {be_pct} / 100) and price <= entry_px:
                    exit_signal = True''')

        init_str = "\n".join(init_lines) if init_lines else ""
        check_str = "".join(check_lines) if check_lines else ""
        update_str = "\n".join(update_lines) if update_lines else ""
        
        return init_str, check_str, update_str
    
    def save(self, output_path: Path) -> None:
        """코드를 파일로 저장
        
        Args:
            output_path: 저장 경로
        """
        raise NotImplementedError("Use generate() with symbols, start_date, end_date parameters")
