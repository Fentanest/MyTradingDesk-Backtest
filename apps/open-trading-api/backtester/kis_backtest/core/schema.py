"""Unified Strategy Schema - Single Source of Truth.

모든 전략 입력(Python 프리셋, YAML 파일)을 표준화하는 Pydantic 스키마.
Generator, Loader, API 등 모든 컴포넌트가 이 스키마를 사용합니다.

핵심 원칙:
1. 단일 키 표준화 (operator, NOT event/type)
2. 타입 안전성 (Pydantic 검증)
3. 자동 정규화 (crosses_above → cross_above)
"""

from __future__ import annotations

import logging
import math
import re
from enum import Enum
from typing import Any, ClassVar, Dict, List, Literal, Optional, Union

logger = logging.getLogger(__name__)

from pydantic import BaseModel, Field, field_validator, model_validator

from kis_backtest.file.normalization import POSITION_SIZING_ALIASES, canonical_sizing_basis


class OperatorType(str, Enum):
    """조건 연산자 - 단일 정의
    
    모든 입력 형식(event, type, operator)을 이 Enum으로 통일합니다.
    """
    GREATER_THAN = "greater_than"
    LESS_THAN = "less_than"
    GREATER_EQUAL = "greater_equal"
    LESS_EQUAL = "less_equal"
    CROSS_ABOVE = "cross_above"
    CROSS_BELOW = "cross_below"
    EQUAL = "equal"
    NOT_EQUAL = "not_equal"
    BREAKS = "breaks"
    BETWEEN = "between"
    RISING = "rising"
    FALLING = "falling"


# 연산자 정규화 맵
OPERATOR_ALIASES = {
    # Python 프리셋에서 사용 (Condition.to_dict)
    "indicator_cross_above": OperatorType.CROSS_ABOVE,
    "indicator_cross_below": OperatorType.CROSS_BELOW,
    # 추가 별칭
    "crosses_above": OperatorType.CROSS_ABOVE,
    "crosses_below": OperatorType.CROSS_BELOW,
    "crossover": OperatorType.CROSS_ABOVE,
    "crossunder": OperatorType.CROSS_BELOW,
    ">": OperatorType.GREATER_THAN,
    "<": OperatorType.LESS_THAN,
    ">=": OperatorType.GREATER_EQUAL,
    "<=": OperatorType.LESS_EQUAL,
    "==": OperatorType.EQUAL,
    "equals": OperatorType.EQUAL,
    "!=": OperatorType.NOT_EQUAL,
    "not_equal": OperatorType.NOT_EQUAL,
    "breaks": OperatorType.BREAKS,
    "gt": OperatorType.GREATER_THAN,
    "lt": OperatorType.LESS_THAN,
    "gte": OperatorType.GREATER_EQUAL,
    "lte": OperatorType.LESS_EQUAL,
}


# 가격 예약어 (지표가 아닌 가격 데이터)
PRICE_FIELDS = frozenset({"close", "open", "high", "low", "volume", "price"})


def _validate_codegen_text(value: Optional[str], field_name: str) -> Optional[str]:
    """생성 Python의 문자열/주석 경계를 깨는 제어문자를 거부한다."""
    if value is not None and any(char in value for char in ("'", '"', "\\", "\r", "\n")):
        raise ValueError(f"{field_name} contains unsupported code-generation characters")
    return value


def _validate_codegen_alias(value: Optional[str], field_name: str) -> Optional[str]:
    """alias 는 생성 코드 식별자 문자(영문·숫자·밑줄)만 허용한다."""
    _validate_codegen_text(value, field_name)
    if value is not None and not re.fullmatch(r"[A-Za-z0-9_]+", value):
        raise ValueError(f"{field_name} contains unsupported code-generation characters")
    return value


class CandlestickSchema(BaseModel):
    """캔들스틱 패턴 스키마

    캔들스틱 패턴은 파라미터가 없고, 신호값(-1, 0, +1)을 반환합니다.

    Attributes:
        id: 패턴 ID (marubozu, doji, engulfing, ...)
        alias: 패턴 별칭 (참조용, 없으면 id 사용)
    """
    id: str = Field(..., description="패턴 ID (marubozu, doji, engulfing, ...)")
    alias: Optional[str] = Field(default=None, description="패턴 별칭 (참조용)")

    @field_validator("alias")
    @classmethod
    def validate_alias(cls, value: Optional[str]) -> Optional[str]:
        return _validate_codegen_alias(value, "candlestick.alias")

    @model_validator(mode='after')
    def set_default_alias(self) -> 'CandlestickSchema':
        """alias가 없으면 id를 기본값으로"""
        if self.alias is None:
            self.alias = self.id
        return self


class IndicatorSchema(BaseModel):
    """지표 스키마

    지표의 모든 정보를 표준화합니다.

    Attributes:
        id: 지표 ID (sma, ema, rsi, macd, ...)
        alias: 지표 내부 키 (자동 생성, Python 식별자, 조건 참조용, 불변)
        name: 표시 이름 (사용자 입력, 특수문자·한글 허용, UI·리포트용)
        params: 지표 파라미터
        output: 출력값 (macd: value/signal/histogram, bollinger: middle/upper/lower)
    """
    id: str = Field(..., description="지표 ID (sma, ema, rsi, macd, ...)")
    alias: Optional[str] = Field(default=None, description="지표 내부 키 (참조용, 불변)")
    name: Optional[str] = Field(default=None, description="표시 이름 (UI·리포트용)")
    params: Dict[str, Any] = Field(default_factory=dict, description="지표 파라미터")
    output: str = Field(default="value", description="출력값")
    benchmark_target: Optional[str] = Field(
        default=None,
        description="beta/alpha 벤치마크 (auto | kospi | kosdaq | kospi200 | spx | comp | dji)",
    )

    @field_validator("alias")
    @classmethod
    def validate_alias(cls, value: Optional[str]) -> Optional[str]:
        return _validate_codegen_alias(value, "indicator.alias")

    @field_validator("name")
    @classmethod
    def validate_display_name(cls, value: Optional[str]) -> Optional[str]:
        if value is not None and any(char in value for char in ("\r", "\n")):
            raise ValueError("indicator.name contains unsupported line breaks")
        return value
    
    @field_validator('id')
    @classmethod
    def validate_indicator_id(cls, v: str) -> str:
        """지표 ID 검증"""
        # 가격 필드는 허용
        if v in PRICE_FIELDS:
            return v
        
        # 순환 import 방지 — 지표 레지스트리 검증은 loader.py에서 수행
        return v
    
    @model_validator(mode='after')
    def set_default_alias(self) -> 'IndicatorSchema':
        """alias가 없으면 id를 기본값으로"""
        if self.alias is None:
            self.alias = self.id
        return self
    
    def get_unique_key(self) -> str:
        """멀티 아웃풋 지표의 고유 키 (중복 초기화 방지)
        
        Returns:
            id + params 해시 (output은 제외)
        """
        params_str = str(sorted(self.params.items()))
        return f"{self.id}:{params_str}"


class ConditionSchema(BaseModel):
    """단일 조건 스키마

    두 지표 또는 지표와 상수를 비교하는 조건.
    캔들스틱 패턴의 신호(bullish/bearish/detected)도 지원.

    Attributes:
        operator: 비교 연산자 (표준화됨) - 캔들스틱 조건 시 None 가능
        indicator: 왼쪽 지표 alias 또는 가격 (close/open/high/low)
        indicator_output: 왼쪽 지표 출력값
        compare_to: 오른쪽 지표 alias (지표 비교 시) 또는 None
        compare_output: 오른쪽 지표 출력값
        compare_scalar: 오른쪽 지표에 적용할 스칼라 (예: MA * 0.9의 0.9)
        compare_operation: 스칼라 연산 종류 (mul, div)
        value: 비교 상수 (숫자 비교 시)
        candlestick: 캔들스틱 패턴 alias (캔들스틱 조건 시)
        signal: 캔들스틱 신호 타입 (bullish, bearish, detected)
        series_target: 어느 종목의 계열을 볼 것인가 — "self"(대상 종목) 또는
            "kospi" 같은 지수/타 종목. 코스피 레짐 필터처럼 **다른 종목**을
            참조하는 조건에 쓴다.
        series_timeframe: 어느 주기의 봉을 볼 것인가 — "1d", "15m" 등.
            기본 구독 주기와 달라도 되며, LEAN 에서는 consolidator 로 만든다.
        candle_reference: 형성 중인 봉을 볼지 마감된 봉을 볼지.
            "last_closed" 는 직전 마감봉 — 형성 중 값으로 판단하면
            같은 봉 안에서 신호가 오락가락한다.
        candle_offset_bars: N봉 전 값을 참조. 0 이면 현재(또는 직전 마감)봉.
    """
    operator: Optional[OperatorType] = Field(default=None, description="비교 연산자")
    indicator: str = Field(default="", description="왼쪽 지표 alias 또는 가격")
    indicator_output: str = Field(default="value", description="왼쪽 지표 출력값")
    compare_to: Optional[str] = Field(default=None, description="오른쪽 지표 alias")
    compare_output: str = Field(default="value", description="오른쪽 지표 출력값")
    compare_scalar: Optional[float] = Field(default=None, description="오른쪽 지표 스칼라/오프셋")
    compare_operation: Optional[str] = Field(default=None, description="연산 종류 (mul, div, add, sub)")
    value: Optional[float] = Field(default=None, description="비교 상수")
    compare_low: Optional[Union[str, float]] = Field(default=None, description="between 하한(양끝 포함)")
    compare_high: Optional[Union[str, float]] = Field(default=None, description="between 상한(양끝 포함)")
    negate: Optional[bool] = Field(default=None, description="조건 결과 반전")
    temporal: Optional[Dict[str, Any]] = Field(default=None, description="시간 양화사 {kind, bars}")
    lookback_bars: Optional[Union[int, str]] = Field(default=None, description="rising/falling 봉 수")
    slope_bars: Optional[Union[int, str]] = Field(default=None, description="기울기 변환 봉 수")
    candlestick: Optional[str] = Field(default=None, description="캔들스틱 패턴 alias")
    signal: Optional[str] = Field(default=None, description="캔들스틱 신호 (bullish, bearish, detected)")
    # ── 다시계열(multi-series) 피연산자 ──────────────────────────────────
    # 종전에는 이 필드들이 스키마에 아예 없어 **파서 단계에서 조용히 버려졌다**.
    # 그래서 `series_timeframe: 15m` 를 적어도 기본 주기로 평가됐고, 그런 전략은
    # 게이트웨이가 아예 Rust 로만 라우팅했다.
    # 조건 그룹이 **비어 있었음**을 나타내는 표식.
    #
    # 종전에는 빈 그룹을 `price > 0`(항상 참)으로 대신했다. entry 라면 "항상
    # 진입"이라 보유 게이트가 막아주지만, **exit 이면 매 봉 청산**이 된다.
    # 실제로 손절·익절만으로 청산하는 전략(`surge_breakout_*`)이 진입 다음 봉에
    # 통째로 청산돼 백테스트가 무의미했다. Rust 는 `!node.conditions.is_empty()`
    # 로 판정해 조건이 없으면 청산 경로 자체를 안 만든다 — 그쪽이 맞다.
    is_empty: bool = Field(default=False, description="빈 조건 그룹(항상 거짓)")
    series_target: Optional[str] = Field(default=None, description="계열 대상 (self | kospi | 종목코드)")
    series_timeframe: Optional[str] = Field(default=None, description="계열 주기 (1d, 15m …)")
    candle_reference: Optional[str] = Field(default=None, description="봉 기준 (last_closed | forming)")
    candle_offset_bars: Optional[int] = Field(default=None, description="N봉 전 참조 (0=현재)")

    @field_validator("indicator", "compare_to", "candlestick")
    @classmethod
    def validate_reference(cls, value: Optional[str]) -> Optional[str]:
        return _validate_codegen_text(value, "condition reference")

    @field_validator('operator', mode='before')
    @classmethod
    def normalize_operator(cls, v: Any) -> Optional[OperatorType]:
        """다양한 입력 형식을 표준화

        - "crosses_above" → CROSS_ABOVE
        - "indicator_cross_above" → CROSS_ABOVE
        - ">" → GREATER_THAN
        - None → None (캔들스틱 조건용)
        """
        if v is None:
            return None

        from ..file.normalization import operator_normalization
        return OperatorType(operator_normalization(v.value if isinstance(v, OperatorType) else v, "condition.operator"))

    @model_validator(mode='after')
    def validate_comparison(self) -> 'ConditionSchema':
        """비교 대상 검증"""
        # 캔들스틱 조건은 signal만 있으면 됨
        if self.candlestick is not None:
            if self.signal is None:
                self.signal = "detected"  # 기본값: 패턴 감지
            # operator는 캔들스틱 조건에서 사용되지 않으므로 기본값 설정
            if self.operator is None:
                self.operator = OperatorType.GREATER_THAN  # 더미 값
            return self

        # 일반 조건: operator 필수
        if self.operator is None:
            raise ValueError("operator is required for non-candlestick conditions")

        from ..file.normalization import validate_comparison
        validate_comparison(self.model_dump(), "condition")
        return self

    def is_candlestick_condition(self) -> bool:
        """캔들스틱 조건인지"""
        return self.candlestick is not None
    
    def is_price_comparison(self) -> bool:
        """왼쪽이 가격 데이터인지"""
        return self.indicator in PRICE_FIELDS
    
    def is_cross_condition(self) -> bool:
        """교차 조건인지"""
        return self.operator in (OperatorType.CROSS_ABOVE, OperatorType.CROSS_BELOW)
    
    def is_scaled_comparison(self) -> bool:
        """오른쪽이 스케일된 지표인지 (예: MA * 0.9)"""
        return self.compare_scalar is not None


class CompositeConditionSchema(BaseModel):
    """복합 조건 스키마 (AND/OR)
    
    여러 조건을 논리 연산자로 결합합니다.
    
    Attributes:
        logic: 논리 연산자 (AND/OR)
        conditions: 조건 목록
    """
    logic: Literal["AND", "OR"] = Field(..., description="논리 연산자")
    conditions: List[Union[ConditionSchema, "CompositeConditionSchema"]] = Field(
        ..., description="조건 목록"
    )
    
    @field_validator('logic', mode='before')
    @classmethod
    def normalize_logic(cls, v: str) -> str:
        """논리 연산자 대문자 정규화"""
        if isinstance(v, str):
            return v.upper()
        return v


# 재귀 참조 해결
CompositeConditionSchema.model_rebuild()


class RiskSchema(BaseModel):
    """리스크 관리 스키마
    
    손절/익절/트레일링 스탑 설정을 표준화합니다.
    """
    stop_loss_pct: Optional[float] = Field(default=None, ge=0, le=100, description="손절 %")
    take_profit_pct: Optional[float] = Field(default=None, ge=0, le=100, description="익절 %")
    trailing_stop_pct: Optional[float] = Field(default=None, ge=0, le=100, description="트레일링 스탑 %")
    # 본전 이동 — 고점이 진입가 +N% 에 닿은 뒤 진입가까지 되돌아오면 청산.
    # 이긴 거래를 진 거래로 만들지 않겠다는 규칙이다. Rust
    # `interpreter.rs` 의 `break_even` 규칙과 같은 정의여야 한다.
    break_even_pct: Optional[float] = Field(default=None, ge=0, le=100, description="본전 이동 %")
    # 손절을 무엇에 대비해 재는가. Rust `StopLossBasis` 와 같은 값이어야 한다.
    #   entry_pct (기본) — 진입가 대비 N% 하락
    #   equity_pct       — 미실현 손실액이 **총자본의 N%** 에 닿으면
    # 종목 비중이 작으면 같은 하락률이어도 equity_pct 는 안 터진다.
    stop_loss_basis: str = Field(default="entry_pct", description="entry_pct | equity_pct")
    max_position_size: Optional[float] = Field(default=None, ge=0, le=1, description="최대 포지션 비율")
    policy: dict[str, Any] = Field(default_factory=dict)
    
    def to_dict(self) -> Dict[str, Any]:
        """risk_management 딕셔너리 형식으로 변환 (하위 호환)"""
        result = {}
        
        if self.stop_loss_pct is not None:
            result["stop_loss"] = {"enabled": True, "percent": self.stop_loss_pct}
        
        if self.take_profit_pct is not None:
            result["take_profit"] = {"enabled": True, "percent": self.take_profit_pct}
        
        if self.trailing_stop_pct is not None:
            result["trailing_stop"] = {"enabled": True, "percent": self.trailing_stop_pct}

        if self.break_even_pct is not None:
            result["break_even"] = {"enabled": True, "percent": self.break_even_pct}
        
        if self.max_position_size is not None:
            result["max_position_size"] = self.max_position_size
        
        return result
    
    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "RiskSchema":
        """기존 risk_management 딕셔너리에서 생성
        
        지원 형식:
        1. {stop_loss: {enabled: true, percent: 5.0}, ...}
        2. {stop_loss_pct: 5.0, ...}
        """
        stop_loss = data.get("stop_loss", {})
        take_profit = data.get("take_profit", {})
        trailing_stop = data.get("trailing_stop", {})
        break_even = data.get("break_even", {})

        from kis_backtest.core.risk_policy import resolve_policy
        return cls(
            policy=resolve_policy({"risk": data}),
            stop_loss_pct=(
                stop_loss.get("percent") if stop_loss.get("enabled")
                else data.get("stop_loss_pct")
            ),
            take_profit_pct=(
                take_profit.get("percent") if take_profit.get("enabled")
                else data.get("take_profit_pct")
            ),
            trailing_stop_pct=(
                trailing_stop.get("percent") if trailing_stop.get("enabled")
                else data.get("trailing_stop_pct")
            ),
            break_even_pct=(
                break_even.get("percent") if break_even.get("enabled")
                else data.get("break_even_pct")
            ),
            stop_loss_basis=_normalize_stop_loss_basis(
                stop_loss.get("basis") if stop_loss.get("enabled") else data.get("stop_loss_basis")
            ),
            max_position_size=data.get("max_position_size"),
        )


def _normalize_stop_loss_basis(raw: Any) -> str:
    """손절 기준 정규화. `contracts/strategy/defaults.json` 별칭 표(Rust·TS 와 같은 정의).

    생략(None)만 기본값(진입가 대비)이다. 모르는 문자열·비문자열은 조용히 기본값으로
    떨어뜨리지 않고 거절한다 — 오타가 다른 손절 기준으로 바뀌면 손실 폭이 달라진다.
    """
    from kis_backtest.file.normalization import (
        STOP_LOSS_BASIS_DEFAULT, canonical_stop_loss_basis,
    )

    if raw is None:
        return STOP_LOSS_BASIS_DEFAULT
    canonical = canonical_stop_loss_basis(raw)
    if canonical is None:
        raise ValueError("RISK_FIELD_INVALID: risk.stop_loss.basis")
    return canonical


class PositionSizingSchema(BaseModel):
    """진입 크기 규칙(전략 기본값).

    **Rust `PositionSizingRule` 과 같은 정의여야 한다.** 어긋나면 같은 전략이
    두 엔진에서 다른 수량을 잡고, 수익률만 다르게 나온다.
    """
    basis: str = Field(..., description="equity_pct | cash_pct | fixed_cash | fixed_qty | risk_pct")
    value: float = Field(..., ge=0, description="비율(%) 또는 금액(원) 또는 수량(주)")

    # `contracts/strategy/defaults.json` 별칭 표(단일 정의, Rust·TS 와 같다).
    ALIASES: ClassVar[dict[str, str]] = POSITION_SIZING_ALIASES

    @model_validator(mode="after")
    def _reject_invalid_sizing(self) -> "PositionSizingSchema":
        if canonical_sizing_basis(self.basis) is None:
            raise ValueError(f"POSITION_SIZING_INVALID: strategy.position_sizing.basis={self.basis!r}")
        if not math.isfinite(self.value) or self.value <= 0:
            raise ValueError("POSITION_SIZING_INVALID: strategy.position_sizing.value")
        return self

    @property
    def normalized_basis(self) -> Optional[str]:
        return canonical_sizing_basis(self.basis)


class StrategySchema(BaseModel):
    """전략 스키마 - Single Source of Truth

    모든 전략 입력을 이 스키마로 통일합니다.
    Python 프리셋, YAML 파일 모두 이 형식으로 변환된 후 처리됩니다.

    Attributes:
        id: 전략 고유 ID
        name: 전략 이름
        category: 카테고리 (trend, momentum, volatility, ...)
        description: 전략 설명
        indicators: 사용 지표 목록
        candlesticks: 사용 캔들스틱 패턴 목록
        entry: 진입 조건
        exit: 청산 조건
        risk: 리스크 관리
        params: 사용자 조정 가능 파라미터
        metadata: 추가 메타데이터
    """
    id: str = Field(..., description="전략 ID")
    name: str = Field(..., description="전략 이름")
    category: str = Field(default="custom", description="카테고리")
    description: str = Field(default="", description="전략 설명")
    indicators: List[IndicatorSchema] = Field(..., description="사용 지표 목록")
    candlesticks: List[CandlestickSchema] = Field(default_factory=list, description="사용 캔들스틱 패턴 목록")
    position_sizing: Optional["PositionSizingSchema"] = Field(default=None, description="진입 크기 규칙")
    entry: Union[ConditionSchema, CompositeConditionSchema] = Field(..., description="진입 조건")
    exit: Union[ConditionSchema, CompositeConditionSchema] = Field(..., description="청산 조건")
    risk: Optional[RiskSchema] = Field(default=None, description="리스크 관리")
    params: Dict[str, Dict[str, Any]] = Field(default_factory=dict, description="파라미터 정의")
    effective_params: dict[str, Any] = Field(default_factory=dict, description="실행 시 확정한 typed 파라미터")
    metadata: Dict[str, Any] = Field(default_factory=dict, description="메타데이터")
    version: str = Field(default="1.0", description="버전")

    @field_validator("id")
    @classmethod
    def validate_strategy_id(cls, value: str) -> str:
        """전략 ID를 코드·경로에 안전한 식별자로 제한한다."""
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", value):
            raise ValueError(
                "strategy.id must be 1-64 characters using letters, numbers, '_' or '-'"
            )
        return value

    @model_validator(mode='after')
    def auto_populate_candlesticks(self) -> 'StrategySchema':
        """조건에서 참조된 캔들스틱 패턴 자동 추가

        YAML에서 candlesticks: 섹션 없이 조건에서 캔들스틱을 참조하면
        자동으로 candlesticks 목록에 추가합니다.

        예: entry.conditions에 candlestick: gravestone_doji_1 이 있으면
        candlesticks: [{id: gravestone_doji, alias: gravestone_doji_1}] 자동 추가
        """
        import re
        from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY

        # 기존 캔들스틱 alias 수집
        existing_aliases = {cs.alias or cs.id for cs in self.candlesticks}

        def collect_candlestick_aliases(cond) -> set:
            """조건에서 캔들스틱 alias 수집"""
            aliases = set()
            if isinstance(cond, CompositeConditionSchema):
                for c in cond.conditions:
                    aliases |= collect_candlestick_aliases(c)
            elif isinstance(cond, ConditionSchema) and cond.candlestick:
                aliases.add(cond.candlestick)
            return aliases

        # entry/exit 조건에서 캔들스틱 alias 수집
        referenced_aliases = set()
        referenced_aliases |= collect_candlestick_aliases(self.entry)
        referenced_aliases |= collect_candlestick_aliases(self.exit)

        # 누락된 캔들스틱 추가
        for alias in referenced_aliases:
            if alias not in existing_aliases:
                # alias에서 base pattern ID 추출 (예: gravestone_doji_1 → gravestone_doji)
                pattern_id = self._extract_pattern_id(alias, CANDLESTICK_REGISTRY)
                if pattern_id:
                    self.candlesticks.append(CandlestickSchema(id=pattern_id, alias=alias))
                else:
                    # 패턴을 찾지 못하면 alias를 그대로 id로 사용 (에러 발생 유도)
                    self.candlesticks.append(CandlestickSchema(id=alias, alias=alias))

        return self

    @staticmethod
    def _extract_pattern_id(alias: str, registry: dict) -> Optional[str]:
        """alias에서 CANDLESTICK_REGISTRY에 있는 pattern ID 추출

        예:
        - gravestone_doji_1 → gravestone_doji
        - doji → doji
        - hammer_2 → hammer
        """
        import re

        # 정확히 일치하면 반환
        if alias in registry:
            return alias

        # _숫자 접미사 제거 후 확인 (예: gravestone_doji_1 → gravestone_doji)
        match = re.match(r'^(.+)_\d+$', alias)
        if match:
            base_id = match.group(1)
            if base_id in registry:
                return base_id

        # 찾지 못함
        return None

    def get_indicator_by_alias(self, alias: str) -> Optional[IndicatorSchema]:
        """별칭으로 지표 찾기"""
        for ind in self.indicators:
            if ind.alias == alias:
                return ind
        return None
    
    def get_unique_indicators(self) -> List[IndicatorSchema]:
        """중복 제거된 지표 목록 (같은 alias는 한 번만 초기화)

        alias가 같으면 같은 Lean 지표 객체를 공유합니다.
        alias가 다르면 각각 별도의 객체로 초기화합니다.
        (예: bb_upper, bb_lower → 각각 BollingerBands 초기화)
        """
        seen_aliases: set = set()
        result: List[IndicatorSchema] = []

        for ind in self.indicators:
            # 가격 필드는 제외
            if ind.id in PRICE_FIELDS:
                continue

            alias = ind.alias or ind.id
            if alias not in seen_aliases:
                seen_aliases.add(alias)
                result.append(ind)

        return result
    
    def collect_all_indicators(self) -> Dict[str, IndicatorSchema]:
        """모든 지표를 alias → IndicatorSchema 맵으로 수집 (first-wins 정책)"""
        result: Dict[str, IndicatorSchema] = {}
        for ind in self.indicators:
            alias = ind.alias or ind.id
            if alias in result:
                logger.warning(
                    f"중복 alias 감지: '{alias}' — 첫 번째 지표만 사용됩니다 "
                    f"(중복: id='{ind.id}')"
                )
                continue
            result[alias] = ind
        return result
    
    def to_dict(self) -> Dict[str, Any]:
        """하위 호환성: 기존 Dict 형식으로 변환"""
        def condition_to_dict(cond: Union[ConditionSchema, CompositeConditionSchema]) -> Dict[str, Any]:
            if isinstance(cond, CompositeConditionSchema):
                return {
                    "logic": cond.logic,
                    "conditions": [condition_to_dict(c) for c in cond.conditions],
                }
            else:
                return {
                    "event": cond.operator.value,  # 하위 호환: event 키 사용
                    "indicator": cond.indicator,
                    "output": cond.indicator_output,
                    "compare_to": cond.compare_to,
                    "compare_output": cond.compare_output,
                    "value": cond.value,
                }
        
        return {
            "id": self.id,
            "name": self.name,
            "category": self.category,
            "description": self.description,
            "indicators": [ind.model_dump() for ind in self.indicators],
            "candlesticks": [cs.model_dump() for cs in self.candlesticks],
            "entry": condition_to_dict(self.entry),
            "exit": condition_to_dict(self.exit),
            "risk_management": self.risk.to_dict() if self.risk else {},
            "params": self.params,
            "metadata": self.metadata,
            "version": self.version,
        }


# ============================================================
# 팩토리 함수
# ============================================================

def parse_condition(data: Dict[str, Any]) -> Union[ConditionSchema, CompositeConditionSchema]:
    """딕셔너리에서 조건 스키마 파싱

    지원 형식:
    1. Python 프리셋: {"event": "cross_above", "indicator": "...", ...}
    2. YAML 파일: {"operator": "cross_above", "indicator": "...", ...}
    3. 복합 조건: {"logic": "AND", "conditions": [...]}
    4. ScaledIndicator: {"compare_scalar": 0.9, "compare_operation": "mul", ...}
    5. 캔들스틱: {"candlestick": "marubozu_1", "signal": "bullish"}
    """
    # 복합 조건 확인
    if "logic" in data and "conditions" in data:
        return CompositeConditionSchema(
            logic=data["logic"],
            conditions=[parse_condition(c) for c in data["conditions"]],
        )

    # 캔들스틱 조건 확인
    if "candlestick" in data:
        return ConditionSchema(
            operator=OperatorType.GREATER_THAN,  # 캔들스틱은 > 0 (bullish) 또는 < 0 (bearish)
            indicator="",
            candlestick=data.get("candlestick"),
            signal=data.get("signal", "detected"),
        )

    # 단일 조건 - operator 키 우선, 없으면 event/type
    operator_value = (
        data.get("operator") or
        data.get("event") or
        data.get("type")
    )

    if not operator_value:
        raise ValueError(f"Condition missing operator/event/type: {data}")

    # output 필드 정규화 (YAML과 Python 모두 지원)
    indicator_output = data.get("indicator_output") or data.get("output", "value")
    compare_output = data.get("compare_output", "value")

    # ScaledIndicator 지원
    compare_scalar = data.get("compare_scalar")
    compare_operation = data.get("compare_operation")

    return ConditionSchema(
        operator=operator_value,
        indicator=data.get("indicator", ""),
        indicator_output=indicator_output,
        compare_to=data.get("compare_to"),
        compare_output=compare_output,
        compare_scalar=compare_scalar,
        compare_operation=compare_operation,
        value=data.get("value"),
    )


def parse_indicators(data: List[Dict[str, Any]]) -> List[IndicatorSchema]:
    """딕셔너리 리스트에서 지표 스키마 파싱"""
    result = []
    for ind_dict in data:
        result.append(IndicatorSchema(
            id=ind_dict.get("id", ""),
            alias=ind_dict.get("alias"),
            name=ind_dict.get("name"),
            params=ind_dict.get("params", {}),
            output=ind_dict.get("output", "value"),
            benchmark_target=ind_dict.get("benchmark_target"),
        ))
    return result
