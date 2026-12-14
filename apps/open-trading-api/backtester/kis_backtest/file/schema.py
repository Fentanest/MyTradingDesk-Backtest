"""Strategy File Schema.

.kis.yaml 파일의 Pydantic 스키마 정의.

"""

from __future__ import annotations

import re
from datetime import datetime
from typing import Any, ClassVar, Dict, List, Literal, Optional, Union

from pydantic import BaseModel, ConfigDict, Field, field_validator, model_validator

from .normalization import (
    boolean_fields,
    known_keys,
    legacy_risk_key_rejection,
    normalize_document,
    validate_risk_fields,
    validate_state_semantics,
)


class ExecutionModel(BaseModel):
    model_config = ConfigDict(extra="forbid")

    @model_validator(mode="before")
    @classmethod
    def reject_unknown_keys(cls, value):
        known_keys(value, " ".join(cls.model_fields), cls.__name__)
        return value


class StrategyMetadata(BaseModel):
    model_config = ConfigDict(extra="allow")
    """전략 메타데이터"""
    name: str = Field(..., description="전략 이름")
    description: str = Field(default="", description="전략 설명")
    author: str = Field(default="user", description="작성자")
    created_at: Optional[datetime] = Field(default=None, description="생성일시")
    updated_at: Optional[datetime] = Field(default=None, description="수정일시")
    tags: List[str] = Field(default_factory=list, description="태그 목록")
    

class IndicatorConfig(ExecutionModel):
    """지표 설정"""
    id: str = Field(..., description="지표 ID (sma, rsi, macd 등)")
    alias: Optional[str] = Field(default=None, description="지표 내부 키 (Python 식별자, 조건 참조용)")
    name: Optional[str] = Field(default=None, description="사용자 표시 이름 (자유 입력, 리포트·UI 표시용)")
    note: str | None = None
    params: Dict[str, Any] = Field(default_factory=dict, description="지표 파라미터")
    output: str = Field(default="value", description="출력값 (macd: value, signal, histogram)")
    benchmark_target: Optional[str] = Field(
        default=None,
        description="beta/alpha 벤치마크 (auto | kospi | kosdaq | kospi200 | spx | comp | dji)",
    )


class TemporalConfig(ExecutionModel):
    """시간 양화사: 최근 bars봉(현재 포함)에 대한 within_bars(하나라도) / consecutive_bars(모두)"""
    kind: Literal["within_bars", "consecutive_bars"]
    bars: int | str


class ConditionConfig(ExecutionModel):
    """조건 설정"""
    indicator: Optional[str] = Field(default=None, description="지표 별칭")
    operator: Optional[str] = Field(default=None, description="연산자 (greater_than, less_than, cross_above, cross_below)")
    compare_to: str | float | int | bool | None = Field(default=None, description="비교 대상 (지표 별칭 또는 숫자)")
    value: str | float | int | bool | None = Field(default=None, description="비교 값 (숫자 또는 $param_name 참조)")
    output: Optional[str] = Field(default=None, description="지표 출력값")
    compare_output: Optional[str] = Field(default=None, description="비교 지표 출력값")
    compare_low: str | float | int | bool | None = Field(default=None, description="between 하한(양끝 포함)")
    compare_high: str | float | int | bool | None = Field(default=None, description="between 상한(양끝 포함)")
    compare_low_output: Optional[str] = Field(default=None, description="하한 지표 출력값")
    compare_high_output: Optional[str] = Field(default=None, description="상한 지표 출력값")
    negate: Optional[bool] = Field(default=None, description="조건 결과 반전")
    temporal: Optional["TemporalConfig"] = Field(default=None, description="시간 양화사")
    lookback_bars: int | str | None = Field(default=None, description="rising/falling 비교 봉 수(2..2000 또는 $param)")
    slope_bars: int | str | None = Field(default=None, description="좌변 기울기 변환 봉 수(2..2000 또는 $param)")
    compare_scalar: Optional[float] = Field(default=None, description="비교 지표 스칼라/오프셋 (예: 0.9, 1000)")
    compare_operation: Optional[str] = Field(default=None, description="연산 종류 (mul, div, add, sub)")
    # 캔들스틱 조건용 필드
    candlestick: Optional[str] = Field(default=None, description="캔들스틱 패턴 별칭")
    signal: Optional[str] = Field(default=None, description="캔들스틱 시그널 (bullish, bearish, detected)")
    action: str | None = None
    sizing_basis: str | None = None
    sizing_value: float | None = None
    # ── 다시계열(multi-series) 피연산자 ──────────────────────────────────
    # 이 계층에 필드가 없으면 YAML 을 읽는 순간 값이 버려져, 아래 core 스키마와
    # 코드젠이 아무리 준비돼 있어도 다시계열 조건을 볼 수 없다.
    series_target: Optional[str] = Field(default=None, description="계열 대상 (self | kospi | 종목코드)")
    series_timeframe: Optional[str] = Field(default=None, description="계열 주기 (1d, 15m …)")
    candle_reference: Optional[str] = Field(default=None, description="봉 기준 (last_closed | forming)")
    candle_offset_bars: int | str | None = Field(default=None, description="N봉 전 참조 (0=현재)")


class ConditionGroupConfig(ExecutionModel):
    """조건 그룹 설정"""
    logic: Literal["AND", "OR"] = Field(default="AND", description="조건 결합 로직")
    conditions: List[ConditionConfig] = Field(default_factory=list, description="조건 목록")
    groups: List["ConditionGroupConfig"] = Field(default_factory=list, description="중첩 조건 그룹(최대 깊이 4)")
    negate: Optional[bool] = Field(default=None, description="그룹 결과 반전")


ConditionConfig.model_rebuild()
ConditionGroupConfig.model_rebuild()


class PositionSizingConfig(ExecutionModel):
    """진입 크기 규칙(전략 기본값).

    종전에는 진입이 무조건 "살 수 있는 만큼 전부"였다. 그러면 손절을 걸어도
    한 종목에 전 재산이 들어가 있어 손절폭이 곧 계좌 낙폭이 된다.
    """
    basis: Optional[str] = Field(
        default=None,
        description="equity_pct | cash_pct | fixed_cash | fixed_qty | risk_pct | atr_risk",
    )
    value: Optional[float] = Field(default=None, description="비율(%) 또는 금액(원) 또는 수량(주)")
    atr_period: Optional[Any] = Field(default=None, description="R2 atr_risk 의 Wilder ATR 기간(원값 보존, 검사는 정규화)")
    atr_multiplier: Optional[Any] = Field(default=None, description="R2 atr_risk 의 ATR 배수(원값 보존, 검사는 정규화)")
    fixed_cash: Optional[float] = Field(
        default=None,
        description="사전 입력 금액. 적혀 있으면 basis 를 덮어쓴다(가장 구체적인 지시)",
    )


class RiskConfig(ExecutionModel):
    """리스크 관리 설정"""
    stop_loss: Optional[Dict[str, Any]] = Field(
        default=None,
        description="손절 설정 {enabled: bool, percent: float, basis: entry_pct|equity_pct}"
    )
    take_profit: Optional[Dict[str, Any]] = Field(
        default=None,
        description="익절 설정 {enabled: bool, percent: float}"
    )
    trailing_stop: Optional[Dict[str, Any]] = Field(
        default=None,
        description="고점 추적 청산 {enabled, percent, bull_percent?, activation_profit_pct?} (계약 1.2)"
    )
    break_even: Optional[Dict[str, Any]] = Field(
        default=None,
        description="본전 이동 {enabled: bool, percent: float}"
    )
    # 원값 보존: 타입·범위는 validate_risk_fields(RISK_FIELD_INVALID)가 본다(문자열 강제 변환 없음).
    max_position_size: Any | None = Field(
        default=None,
        description="최대 포지션 크기 (비율)"
    )
    
    time_stop: dict[str, Any] | None = None
    entry_window: dict[str, Any] | None = None
    # 계약 1.2: 수익 보호·강세장 판정(재정의)·종목별 하루 매수 횟수. 값 검사는 validate_risk_fields.
    profit_protect: dict[str, Any] | None = None
    regime_guard: dict[str, Any] | None = None
    max_daily_buys_per_symbol: Any | None = None
    # S1 계약(실행은 S2): 재진입 대기·추가매수 횟수 한도. 값 검사는 validate_risk_fields.
    reentry_cooldown: dict[str, Any] | None = None
    max_scale_in_count: Any | None = None
    # R2 계약(실행은 R3/R5a): 포트폴리오 위험 한도. 값 검사는 validate_risk_fields.
    max_open_positions: Any | None = None
    daily_loss_limit_pct: Any | None = None
    max_drawdown_limit_pct: Any | None = None
    min_cash_reserve_pct: Any | None = None
    volatility_target: dict[str, Any] | None = None

    @model_validator(mode="before")
    @classmethod
    def validate_declarations(cls, value):
        if isinstance(value, dict):
            # 1.2 에서 삭제된 키는 구조 검사 전에 경로 오류(자동 변환 없음).
            legacy_risk_key_rejection(value)
            fields = {
                'stop_loss': 'enabled percent basis atr_period atr_multiplier',
                'take_profit': 'enabled percent basis atr_period atr_multiplier r_multiple',
                'trailing_stop': 'enabled percent basis bull_percent activation_profit_pct atr_period atr_multiplier',
                'break_even': 'enabled percent basis',
                'time_stop': 'enabled force_exit_at_hhmm max_bars max_days',
                'reentry_cooldown': 'enabled bars after',
                'volatility_target': 'enabled target_annual_pct lookback_bars max_scale',
                'entry_window': 'enabled allow_entry_after_hhmm allow_entry_before_hhmm allow_overnight',
                'profit_protect': 'enabled activation_profit_pct protect_profit_pct',
                'regime_guard': 'enabled bull_floor regime_lookback rsi_period trend_period bull_sell_fraction',
            }
            for key, keys in fields.items():
                # 계약 「검사 순서·첫 오류」 3단계(SPL-S7b): 있는 위험 블록은 매핑이어야 한다.
                if value.get(key) is not None and not isinstance(value.get(key), dict):
                    raise ValueError(f'EXECUTION_TYPE_MISMATCH: risk.{key}: expected mapping')
                known_keys(value.get(key), keys, 'risk.' + key)
                boolean_fields(value.get(key), 'enabled allow_overnight', 'risk.' + key)
        return value

    def to_risk_management_dict(self) -> Dict[str, Any]:
        """RiskManagement 형식으로 변환"""
        result = {}
        
        if self.stop_loss and self.stop_loss.get("enabled"):
            result["stop_loss_pct"] = self.stop_loss.get("percent")
            result["stop_loss_basis"] = self.stop_loss.get("basis")
        
        if self.take_profit and self.take_profit.get("enabled"):
            result["take_profit_pct"] = self.take_profit.get("percent")
        
        if self.trailing_stop and self.trailing_stop.get("enabled"):
            result["trailing_stop_pct"] = self.trailing_stop.get("percent")

        if self.break_even and self.break_even.get("enabled"):
            result["break_even_pct"] = self.break_even.get("percent")
        
        if self.max_position_size:
            result["max_position_size"] = self.max_position_size
        
        return result


class CandlestickConfig(ExecutionModel):
    """캔들스틱 패턴 설정"""
    id: str = Field(..., description="패턴 ID (doji, hammer, engulfing 등)")
    alias: Optional[str] = Field(default=None, description="패턴 별칭")


class StateVariableConfig(ExecutionModel):
    id: str | None = None
    name: str
    value_type: str | None = None
    initial_value: Any = None
    scope: str | None = None


class StateConfig(ExecutionModel):
    scope: str | None = None
    variables: list[StateVariableConfig] = Field(default_factory=list)


class GraphEntrypointConfig(ExecutionModel):
    id: str
    trigger: str


class GraphNodeConfig(ExecutionModel):
    id: str
    kind: str
    title: str | None = None
    subtitle: str | None = None
    description: str | None = None
    position: dict[str, float] | None = None
    data: dict[str, Any] = Field(default_factory=dict)


class GraphEdgeConfig(ExecutionModel):
    id: str | None = None
    source: str
    target: str
    branch: str | None = None
    label: str | None = None


class GraphConfig(ExecutionModel):
    entry_trigger: str | None = None
    entrypoints: list[GraphEntrypointConfig] = Field(default_factory=list)
    nodes: list[GraphNodeConfig] = Field(default_factory=list)
    edges: list[GraphEdgeConfig] = Field(default_factory=list)


class WatchBotConfig(ExecutionModel):
    signal_timeframe: str | None = None
    note: str | None = None
    time_window: dict[str, Any] | None = None
    execution_costs: dict[str, float] | None = None

    @model_validator(mode="before")
    @classmethod
    def validate_declarations(cls, value):
        if isinstance(value, dict):
            boolean_fields(value.get('time_window'), 'allow_overnight', 'watch_bot.time_window')
            known_keys(value.get('time_window'), 'allow_entry_after_hhmm allow_entry_before_hhmm force_exit_at_hhmm allow_overnight', 'watch_bot.time_window')
            known_keys(value.get('execution_costs'), 'commission_rate_pct tax_rate_pct slippage_rate_pct', 'watch_bot.execution_costs')
        return value


class StrategyConfig(ExecutionModel):
    """전략 설정"""
    id: str = Field(..., description="전략 고유 ID")
    category: str = Field(
        default="custom",
        description="카테고리 (trend, momentum, mean_reversion, volatility, oscillator, composite)"
    )
    indicators: List[IndicatorConfig] = Field(
        default_factory=list,
        description="사용 지표 목록"
    )
    candlesticks: List[CandlestickConfig] = Field(
        default_factory=list,
        description="사용 캔들스틱 패턴 목록"
    )
    entry: ConditionGroupConfig = Field(
        default_factory=lambda: ConditionGroupConfig(logic="AND", conditions=[]),
        description="진입 조건"
    )
    exit: ConditionGroupConfig = Field(
        default_factory=lambda: ConditionGroupConfig(logic="OR", conditions=[]),
        description="청산 조건"
    )
    params: Dict[str, Dict[str, Any]] = Field(
        default_factory=dict,
        description="파라미터 정의"
    )
    position_sizing: Optional[PositionSizingConfig] = Field(
        default=None,
        description="진입 크기 규칙(전략 기본값)"
    )
    # O1: 전략 단위 주문 유형. 원값 보존, 값 검사는 normalize_strategy_order(ORDER_FIELD_INVALID).
    order: dict[str, Any] | None = None

    version: int | None = None
    builder_mode: str | None = None
    param_groups: list[dict[str, Any]] | dict[str, dict[str, Any]] | None = None
    state: StateConfig | None = None
    graph: GraphConfig | None = None
    trading: ConditionGroupConfig | None = None

    # $param_name 패턴 (전체 문자열이 $로 시작하는 파라미터 참조인 경우)
    _PARAM_PATTERN = re.compile(r'^\$([a-zA-Z_][a-zA-Z0-9_]*)$')

    @field_validator("id")
    @classmethod
    def validate_strategy_id(cls, value: str) -> str:
        """전략 ID를 코드·경로에 안전한 식별자로 제한한다."""
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", value):
            raise ValueError(
                "strategy.id must be 1-64 characters using letters, numbers, '_' or '-'"
            )
        return value
    _INDICATOR_ID_ALIASES: ClassVar[dict[str, str]] = {
        "max": "maximum",
        "max.": "maximum",
        "highest": "maximum",
        "min": "minimum",
        "min.": "minimum",
        "lowest": "minimum",
    }

    @model_validator(mode='before')
    @classmethod
    def auto_fill_aliases(cls, values: dict) -> dict:
        """alias 없는 지표에 {id}_{counter} 패턴으로 자동 생성 (frontend와 동일 패턴)

        같은 id를 가진 지표가 여러 개일 때 alias 없이 YAML을 작성해도
        sma_1, sma_2 형태로 자동 부여하여 중복 에러를 방지합니다.
        """
        if not isinstance(values, dict):
            return values
        from copy import deepcopy
        values = deepcopy(values)
        id_counters: dict = {}
        references: dict = {}
        aliases: set = set()
        for ind in values.get('indicators', []) + values.get('candlesticks', []):
            if not isinstance(ind, dict):
                continue
            original = ind.get('id', '')
            ind_id = cls._INDICATOR_ID_ALIASES.get(original, original)
            ind['id'] = ind_id
            id_counters[ind_id] = id_counters.get(ind_id, 0) + 1
            if not ind.get('alias'):
                ind['alias'] = f"{ind_id}_{id_counters[ind_id]}"
            aliases.add(ind['alias'])
            for ref in {original, ind_id}:
                references.setdefault(ref, []).append(ind['alias'])
        for stage in ('entry', 'trading', 'exit'):
            group = values.get(stage) or {}
            if not isinstance(group, dict):
                continue
            pending = [group]
            while pending:
                node = pending.pop(0)
                pending.extend(child for child in node.get('groups') or [] if isinstance(child, dict))
                for condition in node.get('conditions', []):
                    if not isinstance(condition, dict):
                        continue
                    for key in ('indicator', 'compare_to', 'compare_low', 'compare_high', 'candlestick'):
                        ref = condition.get(key)
                        if isinstance(ref, str) and ref not in aliases and ref in references:
                            if len(references[ref]) != 1:
                                raise ValueError(f'REFERENCE_AMBIGUOUS: strategy.{stage}.{key}={ref}')
                            condition[key] = references[ref][0]
        return values

    @model_validator(mode='after')
    def validate_unique_aliases(self) -> 'StrategyConfig':
        """auto_fill 후 중복 검증 (auto_fill이 먼저 실행되어 중복 거의 없음)"""
        seen: set = set()
        for ind in self.indicators:
            alias = ind.alias  # auto_fill_aliases가 이미 채워준 상태
            if alias in seen:
                raise ValueError(f"REFERENCE_AMBIGUOUS: 중복된 indicator alias: '{alias}'")
            seen.add(alias)
        for cs in self.candlesticks:
            alias = cs.alias  # auto_fill_aliases가 이미 채워준 상태
            if alias in seen:
                raise ValueError(f"REFERENCE_AMBIGUOUS: 중복된 candlestick alias: '{alias}'")
            seen.add(alias)
        return self

    @model_validator(mode='after')
    def validate_param_references(self) -> 'StrategyConfig':
        """$param_name 참조 검증

        indicators의 params와 conditions의 value에서 $param_name 참조가
        params 딕셔너리에 정의되어 있는지 검증합니다.
        """
        available = set(self.params.keys())

        def check(value: Any, context: str) -> None:
            """값에서 $param_name 참조 검증"""
            if isinstance(value, str):
                match = self._PARAM_PATTERN.match(value)
                if match:
                    param_name = match.group(1)
                    if param_name not in available:
                        raise ValueError(f"PARAM_UNDEFINED: {context}: Unknown param ${param_name}")
            elif isinstance(value, dict):
                for k, v in value.items():
                    check(v, f"{context}.{k}")
            elif isinstance(value, list):
                for i, v in enumerate(value):
                    check(v, f"{context}[{i}]")

        # indicators의 params 검증
        for ind in self.indicators:
            for k, v in ind.params.items():
                check(v, f"indicators[{ind.alias or ind.id}].params.{k}")

        # entry/exit conditions의 value 검증
        for cond in self.entry.conditions:
            if cond.value is not None:
                check(cond.value, f"entry.conditions[].value")
            if cond.compare_to is not None:
                check(cond.compare_to, f"entry.conditions[].compare_to")

        for cond in self.exit.conditions:
            if cond.value is not None:
                check(cond.value, f"exit.conditions[].value")
            if cond.compare_to is not None:
                check(cond.compare_to, f"exit.conditions[].compare_to")

        return self


class KisStrategyFile(ExecutionModel):
    """KIS 전략 파일 (.kis.yaml)

    전략 파일의 전체 구조를 정의합니다.

    Example:
        ```yaml
        version: "1.0"
        metadata:
          name: "내 골든크로스 전략"
          description: "단기 이평이 장기 이평 돌파 시 매수"
          author: "user"
          tags: ["trend", "sma"]

        strategy:
          id: my_golden_cross
          category: trend
          indicators:
            - id: sma
              alias: fast
              params: { period: 5 }
            - id: sma
              alias: slow
              params: { period: 20 }
          entry:
            logic: AND
            conditions:
              - indicator: fast
                operator: cross_above
                compare_to: slow
          exit:
            logic: OR
            conditions:
              - indicator: fast
                operator: cross_below
                compare_to: slow

        risk:
          stop_loss: { enabled: true, percent: 5.0 }
          take_profit: { enabled: true, percent: 15.0 }
          trailing_stop: { enabled: false }
        ```
    """
    version: str = Field(default="1.2", description="파일 버전")
    metadata: StrategyMetadata = Field(..., description="전략 메타데이터")
    strategy: StrategyConfig = Field(..., description="전략 설정")
    risk: Optional[RiskConfig] = Field(
        default=None,
        description="리스크 관리 설정"
    )

    watch_bot: WatchBotConfig | None = None
    ui: dict[str, Any] | None = None

    @model_validator(mode="before")
    @classmethod
    def normalize(cls, value):
        return normalize_document(value)

    @model_validator(mode="after")
    def validate_spl_semantics(self) -> KisStrategyFile:
        """계약 1.2 교차 검사(RISK_FIELD_INVALID → STATE_SEMANTICS_UNRESOLVED), 구조 검사 뒤."""
        validate_risk_fields(self.risk.model_dump(exclude_none=True) if self.risk else {})
        validate_state_semantics(self.strategy.model_dump(exclude_none=True))
        return self

    @field_validator("risk", mode="before")
    @classmethod
    def default_risk_config(cls, v):
        """None이면 기본 RiskConfig 반환"""
        if v is None:
            return RiskConfig()
        return v
    
    @field_validator("version")
    @classmethod
    def validate_version(cls, v: str) -> str:
        """버전 형식 검증"""
        if not v or not v.replace(".", "").isdigit():
            raise ValueError(f"Invalid version format: {v}")
        return v
    
    def document_dict(self):
        """Serialize explicit null state initial values without emitting absent fields."""
        data = self.model_dump(exclude_none=True)
        if self.strategy.state:
            for source, target in zip(self.strategy.state.variables, data['strategy']['state']['variables']):
                if 'initial_value' in source.model_fields_set:
                    target['initial_value'] = source.initial_value
        return data

    def to_strategy_definition(self):
        """StrategyDefinition으로 변환"""
        from kis_backtest.core.strategy import StrategyDefinition
        
        # 지표 변환 (auto_fill_aliases가 이미 alias를 채워준 상태)
        indicators = [
            {
                "id": ind.id,
                "alias": ind.alias,
                "name": ind.name,
                "params": ind.params,
                "output": ind.output,
                "benchmark_target": ind.benchmark_target,
            }
            for ind in self.strategy.indicators
        ]
        
        # 진입 조건 변환 - operator 키를 event 키로도 추가 (하위 호환)
        entry = {
            "logic": self.strategy.entry.logic,
            "conditions": [
                {
                    **cond.model_dump(exclude_none=True),
                    "event": cond.operator,  # 하위 호환: event 키 추가
                }
                for cond in self.strategy.entry.conditions
            ],
        }
        
        # 청산 조건 변환 - operator 키를 event 키로도 추가 (하위 호환)
        exit = {
            "logic": self.strategy.exit.logic,
            "conditions": [
                {
                    **cond.model_dump(exclude_none=True),
                    "event": cond.operator,  # 하위 호환: event 키 추가
                }
                for cond in self.strategy.exit.conditions
            ],
        }
        
        return StrategyDefinition(
            id=self.strategy.id,
            name=self.metadata.name,
            description=self.metadata.description,
            category=self.strategy.category,
            indicators=indicators,
            entry=entry,
            exit=exit,
            params=self.strategy.params,
            risk_management=self.risk.to_risk_management_dict(),
            metadata={
                "author": self.metadata.author,
                "tags": self.metadata.tags,
                "created_at": self.metadata.created_at.isoformat() if self.metadata.created_at else None,
                "updated_at": self.metadata.updated_at.isoformat() if self.metadata.updated_at else None,
            },
            version=self.version,
        )
    
    def to_strategy_schema(self):
        """StrategySchema로 변환 (권장)"""
        from kis_backtest.core.converters import from_yaml_file
        return from_yaml_file(self)
    
    @classmethod
    def from_strategy_definition(cls, definition) -> "KisStrategyFile":
        """StrategyDefinition에서 생성"""
        from kis_backtest.core.strategy import StrategyDefinition
        
        def normalize_condition(cond: dict) -> dict:
            """조건 딕셔너리 정규화 (event → operator)"""
            result = dict(cond)
            # event 키를 operator로 변환
            if "event" in result and "operator" not in result:
                result["operator"] = result.pop("event")
            # type 키도 operator로 변환
            if "type" in result and "operator" not in result:
                result["operator"] = result.pop("type")
            # Internal StrategyDefinition emits both canonical operator and legacy event.
            result.pop("event", None)
            result.pop("type", None)
            # indicator_def, compare_def는 ConditionConfig에 없으므로 제거
            result.pop("indicator_def", None)
            result.pop("compare_def", None)
            return result
        
        # 지표 변환
        indicators = [
            IndicatorConfig(
                id=ind.get("id", ""),
                alias=ind.get("alias"),
                params=ind.get("params", {}),
                output=ind.get("output", "value"),
                benchmark_target=ind.get("benchmark_target"),
            )
            for ind in definition.indicators
        ]
        
        # 진입 조건 변환 - 단일 조건 또는 복합 조건 처리
        entry_conditions = []
        if "conditions" in definition.entry:
            # 복합 조건 (logic + conditions)
            for cond in definition.entry.get("conditions", []):
                entry_conditions.append(ConditionConfig(**normalize_condition(cond)))
        elif "event" in definition.entry or "operator" in definition.entry:
            # 단일 조건
            entry_conditions.append(ConditionConfig(**normalize_condition(definition.entry)))
        
        # 청산 조건 변환 - 단일 조건 또는 복합 조건 처리
        exit_conditions = []
        if "conditions" in definition.exit:
            # 복합 조건 (logic + conditions)
            for cond in definition.exit.get("conditions", []):
                exit_conditions.append(ConditionConfig(**normalize_condition(cond)))
        elif "event" in definition.exit or "operator" in definition.exit:
            # 단일 조건
            exit_conditions.append(ConditionConfig(**normalize_condition(definition.exit)))
        
        # 리스크 설정 변환
        risk = RiskConfig()
        rm = definition.risk_management
        if rm.get("stop_loss_pct"):
            risk.stop_loss = {"enabled": True, "percent": rm["stop_loss_pct"]}
        if rm.get("take_profit_pct"):
            risk.take_profit = {"enabled": True, "percent": rm["take_profit_pct"]}
        if rm.get("trailing_stop_pct"):
            risk.trailing_stop = {"enabled": True, "percent": rm["trailing_stop_pct"]}
        if rm.get("break_even_pct"):
            risk.break_even = {"enabled": True, "percent": rm["break_even_pct"]}
        
        return cls(
            version=definition.version,
            metadata=StrategyMetadata(
                name=definition.name,
                description=definition.description,
                author=definition.metadata.get("author", "user") if definition.metadata else "user",
                tags=definition.metadata.get("tags", []) if definition.metadata else [],
            ),
            strategy=StrategyConfig(
                id=definition.id,
                category=definition.category,
                indicators=indicators,
                entry=ConditionGroupConfig(
                    logic=definition.entry.get("logic", "AND"),
                    conditions=entry_conditions,
                ),
                exit=ConditionGroupConfig(
                    logic=definition.exit.get("logic", "OR"),
                    conditions=exit_conditions,
                ),
                params=definition.params,
            ),
            risk=risk,
        )
