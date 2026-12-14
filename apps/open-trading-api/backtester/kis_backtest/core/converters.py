"""Strategy Converters - 입력 표준화.

다양한 입력 형식을 StrategySchema로 변환합니다.

지원 입력:
1. Python 프리셋 (BaseStrategy 클래스)
2. YAML 파일 (KisStrategyFile)
3. StrategyDefinition (기존 데이터클래스)
4. Dict (API 요청)
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any, Dict, List, Optional, Union

from kis_backtest.core.schema import (
    _normalize_stop_loss_basis,
    CandlestickSchema,
    ConditionSchema,
    CompositeConditionSchema,
    IndicatorSchema,
    OperatorType,
    RiskSchema,
    StrategySchema,
    PRICE_FIELDS,
    parse_condition,
    parse_indicators,
)
from kis_backtest.core.param_resolver import ParamResolver
from kis_backtest.core.risk_policy import portfolio_risk_refusal

if TYPE_CHECKING:
    from kis_backtest.strategies.base import BaseStrategy
    from kis_backtest.core.strategy import StrategyDefinition
    from kis_backtest.core.condition import Condition, CompositeCondition
    from kis_backtest.file.schema import KisStrategyFile


def from_preset(strategy: "BaseStrategy") -> StrategySchema:
    """Python 프리셋 → StrategySchema 변환
    
    BaseStrategy 클래스 인스턴스를 표준 스키마로 변환합니다.
    
    Args:
        strategy: BaseStrategy 인스턴스
    
    Returns:
        StrategySchema
    
    Example:
        @StrategyRegistry.register("my_strategy")
        class MyStrategy(BaseStrategy): ...

        schema = from_preset(MyStrategy())
    """
    # 지표 변환
    indicators = _convert_indicators_from_preset(strategy.indicators())
    
    # 진입/청산 조건 변환
    entry = _convert_condition_from_preset(strategy.entry_condition())
    exit = _convert_condition_from_preset(strategy.exit_condition())
    
    # 리스크 관리 변환
    risk = _convert_risk_from_preset(strategy.risk_management())
    
    return StrategySchema(
        id=strategy.id,
        name=strategy.name,
        category=strategy.category,
        description=strategy.description,
        indicators=indicators,
        entry=entry,
        exit=exit,
        risk=risk,
        params=getattr(strategy, 'params', {}) if hasattr(strategy, 'params') else {},
    )


def from_yaml_file(
    strategy_file: "KisStrategyFile",
    param_overrides: Optional[Dict[str, Any]] = None,
) -> StrategySchema:
    """KisStrategyFile → StrategySchema 변환

    YAML 파일에서 로드된 KisStrategyFile을 표준 스키마로 변환합니다.
    $param_name 참조를 자동으로 해석합니다.

    Args:
        strategy_file: KisStrategyFile 인스턴스
        param_overrides: 파라미터 오버라이드 값 (선택)

    Returns:
        StrategySchema

    Example:
        # 기본값 사용
        schema = from_yaml_file(strategy_file)

        # 파라미터 오버라이드
        schema = from_yaml_file(strategy_file, {"period": 21, "oversold": 25})
    """
    from kis_backtest.core.param_resolver import resolve_document
    from kis_backtest.file.schema import KisStrategyFile
    resolved, effective = resolve_document(strategy_file.model_dump(exclude_none=True), param_overrides)
    strategy_file = KisStrategyFile.model_validate(resolved)
    params = strategy_file.strategy.params

    # 지표 변환 - $param_name 치환
    indicators = []
    for ind in strategy_file.strategy.indicators:
        # params에서 $param_name 참조 해석
        resolved_params = ParamResolver.resolve(ind.params, params, param_overrides)
        indicators.append(IndicatorSchema(
            id=ind.id,
            alias=ind.alias or ind.id,
            name=ind.name,  # 표시 이름 전달 (UI·리포트용)
            params=resolved_params,
            output=ind.output,
            benchmark_target=ind.benchmark_target,
        ))

    # 캔들스틱 패턴 변환
    candlesticks = []
    if hasattr(strategy_file.strategy, 'candlesticks') and strategy_file.strategy.candlesticks:
        for candle in strategy_file.strategy.candlesticks:
            candlesticks.append(CandlestickSchema(
                id=candle.id,
                alias=candle.alias or candle.id,
            ))

    # Condition override > indicator declaration > value, without mutating the source document.
    strategy_file = strategy_file.model_copy(deep=True)
    outputs = {ind.alias or ind.id: ind.output or "value" for ind in strategy_file.strategy.indicators}
    for group in (strategy_file.strategy.entry, strategy_file.strategy.exit):
        if group:
            for cond in group.conditions:
                if cond.output is None:
                    cond.output = outputs.get(cond.indicator, "value")
                if cond.compare_output is None:
                    cond.compare_output = outputs.get(str(cond.compare_to), "value")

    # 진입 조건 변환 - $param_name 치환
    entry = _convert_condition_group(strategy_file.strategy.entry, params, param_overrides)

    # 청산 조건 변환 - $param_name 치환
    exit = _convert_condition_group(strategy_file.strategy.exit, params, param_overrides)

    # 리스크 관리 변환
    risk = _convert_risk_from_yaml(strategy_file.risk)
    from kis_backtest.core.risk_policy import resolve_policy
    policy = resolve_policy(strategy_file.model_dump(exclude_none=True))
    if strategy_file.risk is not None or strategy_file.watch_bot is not None:
        risk = risk or RiskSchema()
        risk.policy = policy
    position_sizing = _convert_position_sizing(
        getattr(strategy_file.strategy, "position_sizing", None), params, param_overrides
    )

    return StrategySchema(
        position_sizing=position_sizing,
        id=strategy_file.strategy.id,
        name=strategy_file.metadata.name,
        category=strategy_file.strategy.category,
        description=strategy_file.metadata.description,
        indicators=indicators,
        candlesticks=candlesticks,
        entry=entry,
        exit=exit,
        risk=risk,
        params=params,
        effective_params=effective,
        metadata={
            "author": strategy_file.metadata.author,
            "tags": strategy_file.metadata.tags,
        },
        version=strategy_file.version,
    )


def from_definition(definition: "StrategyDefinition") -> StrategySchema:
    """StrategyDefinition → StrategySchema 변환
    
    기존 데이터클래스를 표준 스키마로 변환합니다.
    
    Args:
        definition: StrategyDefinition 인스턴스
    
    Returns:
        StrategySchema
    """
    # 지표 변환
    indicators = parse_indicators(definition.indicators)
    
    # 진입/청산 조건 변환
    entry = parse_condition(definition.entry)
    exit = parse_condition(definition.exit)
    
    # 리스크 관리 변환
    risk = RiskSchema.from_dict(definition.risk_management) if definition.risk_management else None
    
    return StrategySchema(
        id=definition.id,
        name=definition.name,
        category=definition.category,
        description=definition.description,
        indicators=indicators,
        entry=entry,
        exit=exit,
        risk=risk,
        params=definition.params,
        metadata=definition.metadata,
        version=definition.version,
    )


def from_dict(data: Dict[str, Any]) -> StrategySchema:
    """딕셔너리 → StrategySchema 변환
    
    API 요청 등에서 받은 딕셔너리를 표준 스키마로 변환합니다.
    
    Args:
        data: 전략 딕셔너리
    
    Returns:
        StrategySchema
    """
    # 지표 변환
    indicators = parse_indicators(data.get("indicators", []))
    
    # 진입/청산 조건 변환
    entry = parse_condition(data.get("entry", {}))
    exit = parse_condition(data.get("exit", {}))
    
    # 리스크 관리 변환
    risk_data = data.get("risk_management") or data.get("risk", {})
    risk = RiskSchema.from_dict(risk_data) if risk_data else None
    
    return StrategySchema(
        id=data.get("id", ""),
        name=data.get("name", ""),
        category=data.get("category", "custom"),
        description=data.get("description", ""),
        indicators=indicators,
        entry=entry,
        exit=exit,
        risk=risk,
        params=data.get("params", {}),
        metadata=data.get("metadata", {}),
        version=data.get("version", "1.0"),
    )


# ============================================================
# 내부 변환 함수
# ============================================================

def _convert_indicators_from_preset(indicators: list) -> List[IndicatorSchema]:
    """Python 프리셋 지표 변환
    
    Indicator 객체 리스트를 IndicatorSchema 리스트로 변환합니다.
    """
    result = []
    
    for ind in indicators:
        # Indicator 객체인 경우
        if hasattr(ind, 'id') and hasattr(ind, 'alias'):
            result.append(IndicatorSchema(
                id=ind.id,
                alias=ind.alias,
                params=ind.params if hasattr(ind, 'params') else {},
                output=ind.output if hasattr(ind, 'output') else "value",
                benchmark_target=getattr(ind, "benchmark_target", None),
            ))
        # Dict인 경우 (to_dict() 결과)
        elif isinstance(ind, dict):
            result.append(IndicatorSchema(
                id=ind.get("id", ""),
                alias=ind.get("alias"),
                params=ind.get("params", {}),
                output=ind.get("output", "value"),
                benchmark_target=ind.get("benchmark_target"),
            ))
    
    return result


def _convert_condition_from_preset(
    condition: Union["Condition", "CompositeCondition"]
) -> Union[ConditionSchema, CompositeConditionSchema]:
    """Python 프리셋 조건 변환
    
    Condition/CompositeCondition 객체를 스키마로 변환합니다.
    """
    from kis_backtest.core.condition import Condition, CompositeCondition
    
    if isinstance(condition, CompositeCondition):
        return CompositeConditionSchema(
            logic=condition.logic,
            conditions=[_convert_condition_from_preset(c) for c in condition.conditions],
        )
    
    # 왼쪽 피연산자 (Indicator)
    left = condition.left
    if hasattr(left, 'alias'):
        indicator = left.alias
        indicator_output = getattr(left, 'output', 'value')
    else:
        indicator = str(left)
        indicator_output = "value"
    
    # 오른쪽 피연산자 (Indicator 또는 숫자)
    right = condition.right
    compare_to: Optional[str] = None
    compare_output = "value"
    value: Optional[float] = None
    
    if hasattr(right, 'alias'):
        compare_to = right.alias
        compare_output = getattr(right, 'output', 'value')
    elif isinstance(right, (int, float)):
        value = float(right)
    
    # 연산자 변환
    operator = _normalize_operator(condition.operator)
    
    return ConditionSchema(
        operator=operator,
        indicator=indicator,
        indicator_output=indicator_output,
        compare_to=compare_to,
        compare_output=compare_output,
        value=value,
        # 다시계열 피연산자를 그대로 넘긴다 — 여기서 빠뜨리면 파싱은 됐는데
        # 코드젠에는 안 보이는 상태가 되어 조용히 기본 주기로 평가된다.
        series_target=getattr(condition, "series_target", None),
        series_timeframe=getattr(condition, "series_timeframe", None),
        candle_reference=getattr(condition, "candle_reference", None),
        candle_offset_bars=getattr(condition, "candle_offset_bars", None),
    )


def _convert_condition_group(
    group,
    params: Optional[Dict[str, Any]] = None,
    overrides: Optional[Dict[str, Any]] = None,
) -> Union[ConditionSchema, CompositeConditionSchema]:
    """YAML 조건 그룹 변환

    ConditionGroupConfig를 스키마로 변환합니다.
    $param_name 참조를 자동으로 해석합니다.

    Args:
        group: ConditionGroupConfig 객체
        params: 파라미터 정의 딕셔너리 (선택)
        overrides: 파라미터 오버라이드 값 (선택)
    """
    # LEAN 변환은 5축 확장(중첩 그룹·NOT·between·시간 양화사·추세·기울기·weekday)을 표현하지
    # 못한다. 조용히 버리면 다른 전략이 실행되므로 명시 거절한다(Rust 엔진으로 라우팅된다).
    if getattr(group, "negate", False) or getattr(group, "groups", None):
        raise ValueError("LEAN_EXTENDED_CONDITION_UNSUPPORTED: nested groups and negate")
    if not group.conditions:
        # 조건이 없다 = **아무 때도 발동하지 않는다**.
        #
        # 항상 참인 `price > 0` 을 돌려주면 exit 에서 매 봉 청산이 된다.
        # 손절·익절만으로 청산하는 전략이 실제로 그렇게 망가졌다.
        return ConditionSchema(
            operator=OperatorType.GREATER_THAN,
            indicator="price",
            value=0,
            is_empty=True,
        )

    if len(group.conditions) == 1:
        # 단일 조건
        cond = group.conditions[0]
        return _convert_yaml_condition(cond, params, overrides)

    # 복합 조건
    return CompositeConditionSchema(
        logic=group.logic,
        conditions=[_convert_yaml_condition(c, params, overrides) for c in group.conditions],
    )


def _convert_yaml_condition(
    cond,
    params: Optional[Dict[str, Any]] = None,
    overrides: Optional[Dict[str, Any]] = None,
) -> ConditionSchema:
    """YAML 단일 조건 변환

    ConditionConfig를 ConditionSchema로 변환합니다.
    $param_name 참조를 자동으로 해석합니다.

    Args:
        cond: ConditionConfig 객체
        params: 파라미터 정의 딕셔너리 (선택)
        overrides: 파라미터 오버라이드 값 (선택)
    """
    if getattr(cond, "negate", None) is True or any(
        getattr(cond, name, None) is not None
        for name in ("temporal", "compare_low", "compare_high", "lookback_bars", "slope_bars")
    ) or any(
        isinstance(getattr(cond, name, None), str) and getattr(cond, name).strip().lower() == "weekday"
        for name in ("indicator", "compare_to", "value")
    ):
        raise ValueError("LEAN_EXTENDED_CONDITION_UNSUPPORTED: extended condition syntax")
    params = params or {}

    # 캔들스틱 조건 처리
    if hasattr(cond, 'candlestick') and cond.candlestick:
        return ConditionSchema(
            candlestick=cond.candlestick,
            signal=getattr(cond, 'signal', None) or "detected",
            series_target=getattr(cond, "series_target", None),
            series_timeframe=getattr(cond, "series_timeframe", None),
            candle_reference=getattr(cond, "candle_reference", None),
            candle_offset_bars=getattr(cond, "candle_offset_bars", None),
        )

    from ..file.normalization import validate_comparison
    validate_comparison(cond.model_dump(), "condition")
    # operator 정규화 (캔들스틱이 아닌 경우에만)
    operator = _normalize_operator(cond.operator) if cond.operator else OperatorType.GREATER_THAN

    # indicator - 가격 필드 처리
    indicator = cond.indicator or "price"
    indicator_output = cond.output or "value"

    # compare_to - 문자열이면 지표 또는 $param_name, 숫자면 value
    compare_to: Optional[str] = None
    compare_output = cond.compare_output or "value"
    value: Optional[float] = None

    if isinstance(cond.compare_to, str):
        # $param_name 참조 확인
        resolved = ParamResolver.resolve(cond.compare_to, params, overrides)
        if isinstance(resolved, (int, float)):
            value = float(resolved)
        else:
            compare_to = resolved
    elif isinstance(cond.compare_to, (int, float)):
        value = float(cond.compare_to)

    # RHS exclusivity was checked above; resolve the sole value declaration.
    if cond.value is not None:
        resolved_value = ParamResolver.resolve(cond.value, params, overrides)
        if isinstance(resolved_value, (int, float)):
            value = float(resolved_value)
        elif isinstance(resolved_value, str):
            # $param_name이 아닌 일반 문자열 (지표 alias 등)
            try:
                value = float(resolved_value)
            except ValueError:
                # 숫자로 변환 불가 - 그대로 유지 (예: 지표 alias)
                compare_to = resolved_value
                value = None
        compare_to = None if value is not None else compare_to

    compare_scalar = getattr(cond, 'compare_scalar', None)
    compare_operation = getattr(cond, 'compare_operation', None)

    return ConditionSchema(
        operator=operator,
        indicator=indicator,
        indicator_output=indicator_output,
        compare_to=compare_to,
        compare_output=compare_output,
        compare_scalar=compare_scalar,
        compare_operation=compare_operation,
        value=value,
        # 다시계열 피연산자를 그대로 넘긴다 — 여기서 빠뜨리면 file 계층까지는
        # 파싱됐는데 코드젠에는 안 보이는 상태가 되어 조용히 기본 주기로 평가된다.
        series_target=getattr(cond, "series_target", None),
        series_timeframe=getattr(cond, "series_timeframe", None),
        candle_reference=getattr(cond, "candle_reference", None),
        candle_offset_bars=getattr(cond, "candle_offset_bars", None),
    )


def _convert_risk_from_preset(risk) -> Optional[RiskSchema]:
    """Python 프리셋 리스크 변환"""
    if risk is None:
        return None
    
    # RiskManagement 객체인 경우
    if hasattr(risk, 'to_dict'):
        risk_dict = risk.to_dict()
    elif isinstance(risk, dict):
        risk_dict = risk
    else:
        return None
    
    from kis_backtest.core.risk_policy import resolve_policy
    return RiskSchema(
        policy=resolve_policy({"risk": risk_dict}),
        stop_loss_pct=risk_dict.get("stop_loss_pct"),
        take_profit_pct=risk_dict.get("take_profit_pct"),
        trailing_stop_pct=risk_dict.get("trailing_stop_pct"),
        break_even_pct=risk_dict.get("break_even_pct"),
        stop_loss_basis=_normalize_stop_loss_basis(risk_dict.get("stop_loss_basis")),
        max_position_size=risk_dict.get("max_position_size"),
    )


def _convert_position_sizing(sizing, params=None, overrides=None) -> Optional["PositionSizingSchema"]:
    """진입 크기 규칙 변환. basis 를 못 알아보면 **None** 이 아니라 예외다.

    조용히 무시하면 "자본의 30%만 넣겠다"고 적어놓고 전액이 들어간다.
    Rust 는 알 수 없는 basis 를 None 으로 흘리지만, 그건 실매매 경로가
    보수적으로 도는 쪽이고 여기서는 사용자에게 알리는 편이 낫다.
    """
    from kis_backtest.core.schema import PositionSizingSchema, _normalize_stop_loss_basis

    if sizing is None:
        return None
    # 명시 금액이 가장 구체적인 지시라 비율 설정을 이긴다.
    fixed_cash = getattr(sizing, "fixed_cash", None)
    if fixed_cash is not None and float(fixed_cash) >= 0:
        return PositionSizingSchema(basis="fixed_cash", value=float(fixed_cash))
    basis = getattr(sizing, "basis", None)
    value = getattr(sizing, "value", None)
    if basis is None or value is None:
        return None
    # `$capital_pct` 처럼 파라미터를 참조할 수 있게 한다 — 지표 파라미터와
    # 같은 해석기를 써야 기본값·오버라이드 규칙이 갈리지 않는다.
    resolved = ParamResolver.resolve({"value": value}, params or {}, overrides or {})
    value = resolved.get("value", value)
    schema = PositionSizingSchema(basis=str(basis), value=float(value))
    if schema.normalized_basis == "atr_risk":
        raise ValueError(portfolio_risk_refusal("strategy.position_sizing.basis=atr_risk"))
    if schema.normalized_basis is None:
        raise ValueError(
            f"알 수 없는 진입 크기 기준입니다: {basis} "
            f"(가능: equity_pct, fixed_cash, fixed_qty, risk_pct)"
        )
    return schema


def _convert_risk_from_yaml(risk) -> Optional[RiskSchema]:
    """YAML 리스크 변환"""
    if risk is None:
        return None
    
    # RiskConfig 객체인 경우
    stop_loss = getattr(risk, 'stop_loss', None)
    take_profit = getattr(risk, 'take_profit', None)
    trailing_stop = getattr(risk, 'trailing_stop', None)
    break_even = getattr(risk, 'break_even', None)

    return RiskSchema(
        stop_loss_pct=(
            stop_loss.get("percent") 
            if stop_loss and stop_loss.get("enabled") 
            else None
        ),
        take_profit_pct=(
            take_profit.get("percent")
            if take_profit and take_profit.get("enabled")
            else None
        ),
        trailing_stop_pct=(
            trailing_stop.get("percent")
            if trailing_stop and trailing_stop.get("enabled")
            else None
        ),
        break_even_pct=(
            break_even.get("percent")
            if break_even and break_even.get("enabled")
            else None
        ),
        stop_loss_basis=_normalize_stop_loss_basis(
            stop_loss.get("basis") if stop_loss and stop_loss.get("enabled") else None
        ),
        max_position_size=getattr(risk, 'max_position_size', None),
    )


def _normalize_operator(op: str) -> OperatorType:
    """연산자 문자열을 OperatorType으로 변환"""
    from kis_backtest.core.schema import OPERATOR_ALIASES
    
    from ..file.normalization import operator_normalization
    return OperatorType(operator_normalization(op.value if isinstance(op, OperatorType) else op, "condition.operator"))
