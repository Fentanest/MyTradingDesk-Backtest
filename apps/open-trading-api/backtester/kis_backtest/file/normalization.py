"""Document-only normalization. Execution/value resolution belongs to the consumers."""
import math
import re
from copy import deepcopy

LEGACY_CANDLESTICK_DECORATION_KEYS = ("is_candlestick", "candlestick_alias", "candlestick_signal")

# Historical graph output selectors were not consumed; do not turn them into overrides.
LEGACY_BUILDER_DECORATION_KEYS = {'trigger': 'strategy', 'indicator': 'display_name', 'condition': 'stage left_indicator_output right_indicator_output', 'state': 'scope', 'action': 'stage', 'risk': 'stop_loss take_profit trailing_stop time_stop entry_window adaptive_exit regime_guard'}

def legacy_normalization(doc):
    version = doc.get('version', '1.0')
    if version not in ('1.0', '1.1', '1.2'):
        raise ValueError(f'SCHEMA_VERSION_UNSUPPORTED: version={version!r}')
    doc['version'] = '1.2'
    strategy = doc.get('strategy')
    params = strategy.get('params') if isinstance(strategy, dict) else None
    for key, value in (params.items() if isinstance(params, dict) else ()):
        if not isinstance(value, dict):
            params[key] = {'default': value}


# Contract 1.2 legacy_risk_key_rejection: this order, first present path wins.
LEGACY_RISK_KEY_PATHS = (('adaptive_exit',), ('regime_guard', 'inhibit_exit_when_bull'), ('regime_guard', 'overheat_rsi'))


def legacy_risk_key_rejection(risk):
    """Removed 1.1 risk keys are errors regardless of enabled; never converted."""
    if not isinstance(risk, dict):
        return
    for path in LEGACY_RISK_KEY_PATHS:
        block = risk
        for key in path[:-1]:
            block = block.get(key) if isinstance(block, dict) else None
        if isinstance(block, dict) and path[-1] in block:
            raise ValueError('RISK_LEGACY_KEY_REMOVED: risk.' + '.'.join(path))


def _number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def _integer(value):
    return _number(value) and float(value).is_integer()  # 계약: 5 와 5.0 모두 정수


def validate_risk_fields(risk):
    """Contract 1.2 RISK_FIELD_INVALID cross/range checks (after structure checks)."""
    risk = risk if isinstance(risk, dict) else {}
    trailing = risk.get('trailing_stop') if isinstance(risk.get('trailing_stop'), dict) else {}
    protect = risk.get('profit_protect') if isinstance(risk.get('profit_protect'), dict) else {}
    regime = risk.get('regime_guard') if isinstance(risk.get('regime_guard'), dict) else {}

    def fail(path):
        raise ValueError(f'RISK_FIELD_INVALID: risk.{path}')

    # 4.0(SPL-S7b): 기존 수 필드도 같은 코드, 1.2 필드보다 먼저.
    for block in ('stop_loss', 'take_profit', 'trailing_stop', 'break_even'):
        percent = risk[block].get('percent') if isinstance(risk.get(block), dict) else None
        if percent is not None and not (_number(percent) and percent >= 0):
            fail(f'{block}.percent')
    cap = risk.get('max_position_size')
    if cap is not None and not (_number(cap) and 0 <= cap <= 1):
        fail('max_position_size')
    for key in ('bull_percent', 'activation_profit_pct'):
        if trailing.get(key) is not None and not (_number(trailing[key]) and trailing[key] >= 0):
            fail(f'trailing_stop.{key}')
    if trailing.get('bull_percent') is not None and regime.get('enabled') is not True:
        fail('trailing_stop.bull_percent')
    activation, floor = protect.get('activation_profit_pct'), protect.get('protect_profit_pct')
    if protect.get('enabled') is True and activation is None:
        fail('profit_protect.activation_profit_pct')
    if activation is not None and not (_number(activation) and activation > 0):
        fail('profit_protect.activation_profit_pct')
    if protect.get('enabled') is True and floor is None:
        fail('profit_protect.protect_profit_pct')
    if floor is not None and not (_number(floor) and floor >= 0 and (activation is None or floor < activation)):
        fail('profit_protect.protect_profit_pct')
    checks = {'bull_floor': lambda v: _number(v) and 0 <= v <= 100,
              'regime_lookback': lambda v: _integer(v) and v >= 1,
              'rsi_period': lambda v: _integer(v) and v >= 1,
              'trend_period': lambda v: _integer(v) and v >= 1}
    for key, valid in checks.items():
        if regime.get(key) is None:
            if regime.get('enabled') is True:
                fail(f'regime_guard.{key}')
        elif not valid(regime[key]):
            fail(f'regime_guard.{key}')
    fraction = regime.get('bull_sell_fraction')
    if fraction is not None and not (_number(fraction) and 0 < fraction <= 1):
        fail('regime_guard.bull_sell_fraction')
    buys = risk.get('max_daily_buys_per_symbol')
    if buys is not None and not (_integer(buys) and buys >= 1):
        fail('max_daily_buys_per_symbol')


def validate_state_semantics(strategy):
    """Contract 1.2: scope per_symbol only; write_mode omitted/overwrite/stamp_once only."""
    strategy = strategy if isinstance(strategy, dict) else {}
    state = strategy.get('state') if isinstance(strategy.get('state'), dict) else {}
    if state.get('scope') not in (None, 'per_symbol'):
        raise ValueError('STATE_SEMANTICS_UNRESOLVED: strategy.state.scope')
    for i, variable in enumerate(state.get('variables') or []):
        if isinstance(variable, dict) and variable.get('scope') not in (None, 'per_symbol'):
            raise ValueError(f'STATE_SEMANTICS_UNRESOLVED: strategy.state.variables[{i}].scope')
    graph = strategy.get('graph') if isinstance(strategy.get('graph'), dict) else {}
    for i, node in enumerate(graph.get('nodes') or []):
        data = node.get('data') if isinstance(node, dict) else None
        if isinstance(data, dict) and data.get('write_mode') not in (None, 'overwrite', 'stamp_once'):
            raise ValueError(f'STATE_SEMANTICS_UNRESOLVED: strategy.graph.nodes[{i}].data.write_mode')


def indicator_output_normalization(condition, path):
    if 'indicator_output' in condition:
        legacy = condition['indicator_output']
        if 'output' in condition and (type(condition['output']) is not type(legacy) or condition['output'] != legacy):
            raise ValueError(f'OUTPUT_ALIAS_CONFLICT: {path}: output={condition["output"]!r}, indicator_output={legacy!r}')
        condition['output'] = condition.pop('indicator_output')


def timeframe_normalization(value, path):
    if not isinstance(value, str) or not re.fullmatch(r'(?:context|[1-9][0-9]*m|1d|1w|1mo|1y|\$(?:params\.)?[A-Za-z_][A-Za-z0-9_]*)', value):
        raise ValueError(f'TIMEFRAME_UNSUPPORTED: {path}={value!r}')
    return value


def operator_normalization(value, path):
    aliases = {
        'greater_than': 'greater_than', '>': 'greater_than', 'gt': 'greater_than',
        'less_than': 'less_than', '<': 'less_than', 'lt': 'less_than',
        'greater_equal': 'greater_equal', '>=': 'greater_equal', 'gte': 'greater_equal',
        'less_equal': 'less_equal', '<=': 'less_equal', 'lte': 'less_equal',
        'equal': 'equal', 'equals': 'equal', '==': 'equal', 'not_equal': 'not_equal', '!=': 'not_equal',
        'cross_above': 'cross_above', 'crosses_above': 'cross_above', 'crossover': 'cross_above', 'indicator_cross_above': 'cross_above',
        'cross_below': 'cross_below', 'crosses_below': 'cross_below', 'crossunder': 'cross_below', 'indicator_cross_below': 'cross_below', 'breaks': 'breaks',
    }
    if isinstance(value, str) and value.strip().lower() == 'between':
        raise ValueError(f'OPERATOR_BETWEEN_UNRESOLVED: {path}')
    normalized = aliases.get(value.strip().lower()) if isinstance(value, str) else None
    if normalized is None:
        raise ValueError(f'OPERATOR_UNSUPPORTED: {path}={value!r}')
    return normalized


def boolean_fields(value, keys, path):
    if isinstance(value, dict):
        for key in keys.split():
            if key in value and type(value[key]) is not bool:
                raise ValueError(f'EXECUTION_TYPE_MISMATCH: {path}.{key}: expected boolean')


def known_keys(value, keys, path):
    if isinstance(value, dict):
        for key in value:
            if key not in keys.split():
                raise ValueError(f'UNKNOWN_EXECUTION_KEY: {path}.{key}')


# Same table as schema node_data.x-kind-keys; verified by contract test.
NODE_DATA_KEYS_BY_KIND = {'trigger': 'mode trigger open close', 'indicator': 'mode alias indicator_id params output benchmark_target series_target series_timeframe candle_reference candle_offset_bars param_group', 'condition': 'mode expression operator compare_scalar compare_operation logic condition_count series_target series_timeframe candle_reference candle_offset_bars left_type left_value left_price_field left_indicator_alias left_output left_fundamental_field left_session_field left_event_field left_series_target left_series_timeframe right_type right_value right_price_field right_indicator_alias right_output right_fundamental_field right_session_field right_event_field right_series_target right_series_timeframe', 'state': 'state_action variable write_expression write_mode state', 'action': 'mode action size_mode size_value sizing_basis sizing_value', 'risk': 'rule anchor max_bars after before', 'flow': 'flow position_states position_state bars'}


def normalize_document(value):
    doc = deepcopy(value)
    if not isinstance(doc, dict):
        return doc
    for key in ('strategy', 'risk', 'metadata', 'watch_bot'):
        if hasattr(doc.get(key), 'model_dump'):
            doc[key] = doc[key].model_dump(exclude_none=True)
    # 계약 「검사 순서·첫 오류」: version → 옛 risk 키 → 기존 구조 검사.
    legacy_normalization(doc)
    legacy_risk_key_rejection(doc.get('risk'))
    from ..core.param_resolver import validate_reference_locations
    validate_reference_locations(doc)
    strategy = doc.get('strategy', {})
    for name, definition in strategy.get('params', {}).items():
        path = f'strategy.params.{name}'
        known_keys(definition, 'default type options min max step title label description runtime_input group', path)
        boolean_fields(definition, 'runtime_input', path)
        for i, option in enumerate(definition.get('options', [])):
            known_keys(option, 'value label', f'{path}.options[{i}]')
    for stage in ('entry', 'trading', 'exit'):
        group = strategy.get(stage)
        if isinstance(group, dict):
            group.setdefault('logic', 'OR' if stage == 'exit' else 'AND')
            for i, condition in enumerate(group.get('conditions', [])):
                path = f'strategy.{stage}.conditions[{i}]'
                indicator_output_normalization(condition, path)
                validate_comparison(condition, path)
                if 'operator' in condition:
                    condition['operator'] = operator_normalization(condition['operator'], path + '.operator')
                if 'series_timeframe' in condition:
                    timeframe_normalization(condition['series_timeframe'], path + '.series_timeframe')
    for i, node in enumerate(strategy.get('graph', {}).get('nodes', [])):
        data = node.get('data', {})
        path = f'strategy.graph.nodes[{i}].data'
        kind = node.get('kind', '')
        if kind not in NODE_DATA_KEYS_BY_KIND:
            raise ValueError(f'UNKNOWN_EXECUTION_KEY: strategy.graph.nodes[{i}].kind={kind!r}')
        # legacy_candlestick_decoration_normalization: legacy 캔들 장식 key 제거.
        if kind == 'condition':
            for key in LEGACY_CANDLESTICK_DECORATION_KEYS:
                data.pop(key, None)
        for key in LEGACY_BUILDER_DECORATION_KEYS.get(kind, "").split():
            data.pop(key, None)
        known_keys(data, NODE_DATA_KEYS_BY_KIND[kind], path)
        if 'operator' in data:
            data['operator'] = operator_normalization(data['operator'], path + '.operator')
        for key in ('series_timeframe', 'left_series_timeframe', 'right_series_timeframe'):
            if key in data:
                timeframe_normalization(data[key], path + '.' + key)
    watch = doc.get('watch_bot') or {}
    if 'signal_timeframe' in watch:
        timeframe_normalization(watch['signal_timeframe'], 'watch_bot.signal_timeframe')
    return doc


def validate_comparison(condition, path):
    if condition.get('candlestick') is not None or condition.get('empty_group'):
        return
    rhs = [k for k in ('compare_to', 'value') if condition.get(k) is not None]
    if len(rhs) == 2:
        raise ValueError(f'RHS_AMBIGUOUS: {path}')
    if not rhs:
        raise ValueError(f'RHS_MISSING: {path}')
    scalar, operation = condition.get('compare_scalar'), condition.get('compare_operation')
    import math
    if (operation is not None and (scalar is None or operation not in ('mul', 'div', 'add', 'sub'))
            or scalar is not None and (isinstance(scalar, bool) or not isinstance(scalar, (int, float)) or not math.isfinite(scalar))):
        raise ValueError(f'COMPARE_OPERATION_INVALID: {path}')
    if operation == 'div' and scalar == 0:
        raise ValueError(f'COMPARE_DIV_ZERO: {path}')
