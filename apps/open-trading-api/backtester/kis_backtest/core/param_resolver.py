"""Parameter Resolver for $param_name bindings.

$param_name 참조를 실제 값으로 치환하는 유틸리티 클래스.

Usage:
    params = {
        "period": {"default": 14, "min": 2, "max": 100},
        "threshold": {"default": 30, "min": 0, "max": 50}
    }

    # 단일 값 치환
    value = ParamResolver.resolve("$period", params)  # → 14

    # 딕셔너리 치환
    indicator_params = {"period": "$period"}
    resolved = ParamResolver.resolve(indicator_params, params)  # → {"period": 14}

    # 오버라이드 적용
    resolved = ParamResolver.resolve("$period", params, {"period": 21})  # → 21
"""

from __future__ import annotations

import re
from typing import Any, Dict, List, Optional, Union


class ParamResolver:
    """$param_name 참조를 실제 값으로 치환하는 유틸리티 클래스."""

    # $param_name 또는 $params.param_name 패턴
    PATTERN = re.compile(r'^\$(?:params\.)?([a-zA-Z_][a-zA-Z0-9_]*)$')

    @classmethod
    def resolve(
        cls,
        value: Any,
        params: Dict[str, Union[Dict[str, Any], Any]],
        overrides: Optional[Dict[str, Any]] = None,
    ) -> Any:
        """단일 값 또는 구조 전체의 $param_name 참조를 치환.

        Args:
            value: 치환할 값 (문자열, 딕셔너리, 리스트, 또는 기본값)
            params: 파라미터 정의 딕셔너리
                    {"period": {"default": 14, ...}} 또는 {"period": 14}
            overrides: 오버라이드 값 딕셔너리 (선택)

        Returns:
            치환된 값

        Raises:
            ValueError: 알 수 없는 파라미터 참조

        Example:
            >>> params = {"period": {"default": 14}}
            >>> ParamResolver.resolve("$period", params)
            14
            >>> ParamResolver.resolve("$period", params, {"period": 21})
            21
        """
        resolved_params = effective_params(params, overrides)
        if isinstance(value, str):
            match = cls.PATTERN.fullmatch(value)
            if match:
                name = match.group(1)
                if name not in resolved_params:
                    raise ValueError(f"PARAM_UNDEFINED: Unknown param reference: ${name}")
                return resolved_params[name]
            if '$' in value:
                raise ValueError(f"PARAM_REFERENCE_INVALID: {value}")
            return value

        if isinstance(value, dict):
            return {k: cls.resolve(v, params, overrides) for k, v in value.items()}

        if isinstance(value, list):
            return [cls.resolve(v, params, overrides) for v in value]

        # 숫자, None 등 기본 타입은 그대로 반환
        return value

    @classmethod
    def resolve_indicators(
        cls,
        indicators: List[Dict[str, Any]],
        params: Dict[str, Union[Dict[str, Any], Any]],
        overrides: Optional[Dict[str, Any]] = None,
    ) -> List[Dict[str, Any]]:
        """모든 indicator params의 $param_name 참조를 치환.

        Args:
            indicators: 지표 정의 리스트
            params: 파라미터 정의 딕셔너리
            overrides: 오버라이드 값 딕셔너리 (선택)

        Returns:
            치환된 지표 정의 리스트

        Example:
            >>> indicators = [{"id": "rsi", "params": {"period": "$period"}}]
            >>> params = {"period": {"default": 14}}
            >>> ParamResolver.resolve_indicators(indicators, params)
            [{"id": "rsi", "params": {"period": 14}}]
        """
        result = []
        for ind in indicators:
            new_ind = dict(ind)
            if "params" in ind:
                new_ind["params"] = cls.resolve(ind["params"], params, overrides)
            result.append(new_ind)
        return result

    @classmethod
    def resolve_conditions(
        cls,
        conditions: List[Dict[str, Any]],
        params: Dict[str, Union[Dict[str, Any], Any]],
        overrides: Optional[Dict[str, Any]] = None,
    ) -> List[Dict[str, Any]]:
        """조건의 value 필드 등에서 $param_name 참조를 치환.

        Args:
            conditions: 조건 정의 리스트
            params: 파라미터 정의 딕셔너리
            overrides: 오버라이드 값 딕셔너리 (선택)

        Returns:
            치환된 조건 정의 리스트

        Example:
            >>> conditions = [{"indicator": "rsi", "operator": "cross_above", "value": "$oversold"}]
            >>> params = {"oversold": {"default": 30}}
            >>> ParamResolver.resolve_conditions(conditions, params)
            [{"indicator": "rsi", "operator": "cross_above", "value": 30}]
        """
        result = []
        for cond in conditions:
            new_cond = dict(cond)
            # value 필드 치환
            if "value" in cond and cond["value"] is not None:
                new_cond["value"] = cls.resolve(cond["value"], params, overrides)
            # compare_to 필드도 치환 (지표 alias 또는 숫자)
            if "compare_to" in cond and cond["compare_to"] is not None:
                resolved = cls.resolve(cond["compare_to"], params, overrides)
                new_cond["compare_to"] = resolved
            result.append(new_cond)
        return result

    @classmethod
    def extract_param_refs(cls, value: Any) -> List[str]:
        """값에서 모든 $param_name 참조를 추출.

        Args:
            value: 검사할 값

        Returns:
            파라미터 이름 리스트 ($ 제외)

        Example:
            >>> ParamResolver.extract_param_refs({"a": "$foo", "b": "$bar"})
            ["foo", "bar"]
        """
        refs = []

        if isinstance(value, str):
            match = cls.PATTERN.match(value)
            if match:
                refs.append(match.group(1))
        elif isinstance(value, dict):
            for v in value.values():
                refs.extend(cls.extract_param_refs(v))
        elif isinstance(value, list):
            for v in value:
                refs.extend(cls.extract_param_refs(v))

        return refs

    @classmethod
    def validate_refs(
        cls,
        value: Any,
        params: Dict[str, Any],
        context: str = "",
    ) -> List[str]:
        """값의 모든 $param_name 참조가 유효한지 검증.

        Args:
            value: 검사할 값
            params: 파라미터 정의 딕셔너리
            context: 에러 메시지용 컨텍스트

        Returns:
            에러 메시지 리스트 (빈 리스트면 유효)

        Example:
            >>> params = {"period": {"default": 14}}
            >>> ParamResolver.validate_refs("$unknown", params)
            ["Unknown param reference: $unknown"]
        """
        errors = []
        available = set(params.keys())

        def check(v: Any, ctx: str) -> None:
            if isinstance(v, str):
                match = cls.PATTERN.match(v)
                if match:
                    name = match.group(1)
                    if name not in available:
                        err_ctx = f"{ctx}: " if ctx else ""
                        errors.append(f"{err_ctx}Unknown param reference: ${name}")
            elif isinstance(v, dict):
                for k, sub_v in v.items():
                    check(sub_v, f"{ctx}.{k}" if ctx else k)
            elif isinstance(v, list):
                for i, sub_v in enumerate(v):
                    check(sub_v, f"{ctx}[{i}]" if ctx else f"[{i}]")

        check(value, context)
        return errors


_STAGE_CONDITION_PATH = re.compile(
    r'strategy\.(?:entry|trading|exit)(?:\.groups\[\])*\.conditions\[\]\.(?P<key>[a-z_]+(?:\.bars)?)')
_STAGE_CONDITION_KEYS = frozenset((
    'indicator', 'compare_to', 'value', 'compare_low', 'compare_high', 'series_target', 'series_timeframe',
    'candle_reference', 'candle_offset_bars', 'lookback_bars', 'slope_bars', 'temporal.bars'))


def _allowed(path):
    stage_condition = _STAGE_CONDITION_PATH.fullmatch(path)
    return (
        stage_condition is not None and stage_condition.group('key') in _STAGE_CONDITION_KEYS
        or
        path == 'strategy.indicators[].id'
        or path.startswith('strategy.indicators[].params.')
        or path.startswith('strategy.state.variables[].initial_value')
        or path.startswith('strategy.graph.nodes[].data.params.')
        or any(path == f'strategy.graph.nodes[].data.{key}' for key in (
            'indicator_id', 'params', 'left_value', 'right_value', 'series_target',
            'series_timeframe', 'candle_reference', 'candle_offset_bars', 'size_value', 'write_expression',
            'low_value', 'high_value', 'lookback_bars', 'slope_bars', 'temporal_bars'))
    )


def _kind(value):
    if type(value) in (int, float):
        return 'number'
    return {bool: 'boolean', str: 'string', list: 'array', dict: 'object'}.get(type(value), 'null')


def _finite(value):
    import math
    if value is None:
        return False
    if type(value) is float:
        return math.isfinite(value)
    if isinstance(value, (dict, list)):
        return all(_finite(v) for v in (value.values() if isinstance(value, dict) else value))
    return True


def effective_params(definitions, overrides=None):
    overrides = overrides or {}
    result = {}
    for name, definition in definitions.items():
        default = definition.get('default') if isinstance(definition, dict) else definition
        value = overrides.get(name, default)
        declared = definition.get('type', '') if isinstance(definition, dict) else ''
        expected = {'bool': 'boolean', 'int': 'number', 'float': 'number'}.get(declared, declared)
        if expected in ('', 'select'):
            expected = _kind(default)
        if not _finite(value) or _kind(value) != expected or declared == 'int' and type(value) is not int:
            raise ValueError(f'PARAM_TYPE_MISMATCH: strategy.params.{name}: expected {expected}')
        result[name] = value
    return result


# Numeric consumers in Rust indicator_map; boolean allow_overnight is not coerced.
_NUMERIC_INDICATOR_PARAMS = frozenset("af_max af_start af_step allow_entry_after_hhmm allow_entry_before_hhmm anchor_percent atr_long_period atr_period base_trail_pct baseline_window_bars bear_ceiling breakout_pct bull_floor bull_trail_pct d_period down_period fast fast_period force_exit_at_hhmm group_bars k_period kijun left_bars lookback_bars min_atr_ratio min_score min_volume_ratio multiplier offset_bars opening_bars other_side_percent other_side_ratio overheat_rsi period pivot_span pullback_pct rebound_pct regime_lookback right_bars rsi_period scale senkou_b signal slope_lookback slow slow_period std tenkan threshold_ratio trend_period up_period volume_period width window_bars".split())

def _validate_bound(value, path):
    key = path.rsplit('.', 1)[-1]
    numeric = ('.params.' in path and key in _NUMERIC_INDICATOR_PARAMS) or key in ('candle_offset_bars', 'size_value')
    string = ('.params.' in path and key in ('direction', 'source', 'anchor_side', 'other_side_mode')) or key in ('id', 'indicator_id', 'indicator', 'series_target', 'series_timeframe', 'candle_reference')
    rhs = key in ('value', 'compare_to', 'compare_low', 'compare_high', 'left_value', 'right_value', 'low_value', 'high_value')
    bars_minimum = {'lookback_bars': 2, 'slope_bars': 2, 'bars': 1, 'temporal_bars': 1}.get(key) if '.params.' not in path else None
    numeric_string = False
    if rhs and isinstance(value, str):
        try:
            float(value)
            numeric_string = True
        except ValueError:
            pass
    if (not _finite(value) or numeric and _kind(value) != 'number'
            or string and not isinstance(value, str)
            or rhs and (_kind(value) not in ('number', 'string') or numeric_string)):
        raise ValueError(f'PARAM_TYPE_MISMATCH: {path}')
    if bars_minimum is not None and not (type(value) is int and bars_minimum <= value <= 2000):
        raise ValueError(f'PARAM_TYPE_MISMATCH: {path}: expected integer {bars_minimum}..2000')
    if key == 'series_timeframe' and not re.fullmatch(r'(?:context|[1-9][0-9]*m|1d|1w|1mo|1y)', value):
        raise ValueError(f'PARAM_TYPE_MISMATCH: {path}: invalid timeframe')
    if key == 'candle_reference' and value not in ('last_closed', 'closed_offset', 'forming'):
        raise ValueError(f'PARAM_TYPE_MISMATCH: {path}: invalid candle reference')
    if key == 'candle_offset_bars' and (type(value) is not int or value < 0):
        raise ValueError(f'PARAM_TYPE_MISMATCH: {path}: expected nonnegative integer')


def _walk(value, schema_path='', path='', params=None):
    key = schema_path.rsplit('.', 1)[-1]
    display = schema_path in (
        'watch_bot.note', 'strategy.indicators[].name', 'strategy.indicators[].note',
        'strategy.graph.nodes[].title', 'strategy.graph.nodes[].subtitle',
        'strategy.graph.nodes[].description', 'strategy.graph.nodes[].position')
    if schema_path in ('metadata', 'ui', 'strategy.params', 'strategy.param_groups',
                       'strategy.graph.nodes[].data.expression') or display:
        return value
    if isinstance(value, str) and '$' in value:
        match = ParamResolver.PATTERN.fullmatch(value)
        if key == 'write_expression' and not match:
            return value  # existing expression language, not string interpolation
        if not match or not _allowed(schema_path):
            raise ValueError(f'PARAM_REFERENCE_INVALID: {path}')
        if params is not None:
            name = match.group(1)
            if name not in params:
                raise ValueError(f'PARAM_UNDEFINED: {path}: ${name}')
            value = params[name]
            _validate_bound(value, path)
            if key == 'write_expression':
                import json
                if _kind(value) not in ('number', 'string', 'boolean'):
                    raise ValueError(f'PARAM_TYPE_MISMATCH: {path}: expected expression scalar')
                value = json.dumps(value, ensure_ascii=False)
        return value
    if isinstance(value, dict):
        return {k: _walk(v, f'{schema_path}.{k}' if schema_path else k,
                         f'{path}.{k}' if path else k, params) for k, v in value.items()}
    if isinstance(value, list):
        return [_walk(v, f'{schema_path}[]', f'{path}[{i}]', params) for i, v in enumerate(value)]
    if params is not None and _allowed(schema_path) and key == 'period':
        _validate_bound(value, path)
    return value


def validate_reference_locations(document):
    _walk(document)


def resolve_document(document, overrides=None):
    """Bind only the contract's execution fields; retain definition/editor bytes."""
    from copy import deepcopy
    params = effective_params(document.get('strategy', {}).get('params', {}), overrides)
    resolved = _walk(deepcopy(document), params=params)
    for i, variable in enumerate((resolved.get('strategy', {}).get('state') or {}).get('variables', [])):
        if variable.get('value_type') and 'initial_value' in variable:
            initial = variable['initial_value']
            # Legacy builder numeric state starts unset; preserve explicit null.
            if initial is not None and (not _finite(initial) or _kind(initial) != variable['value_type']):
                raise ValueError(f'PARAM_TYPE_MISMATCH: strategy.state.variables[{i}].initial_value')
    return resolved, {**(overrides or {}), **params}
