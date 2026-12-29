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
    # S1 확장: 정수 ≥ 1 필드.
    for path, value in (('max_scale_in_count', risk.get('max_scale_in_count')),
                        ('time_stop.max_bars', (risk.get('time_stop') or {}).get('max_bars') if isinstance(risk.get('time_stop'), dict) else None),
                        ('time_stop.max_days', (risk.get('time_stop') or {}).get('max_days') if isinstance(risk.get('time_stop'), dict) else None),
                        ('reentry_cooldown.bars', (risk.get('reentry_cooldown') or {}).get('bars') if isinstance(risk.get('reentry_cooldown'), dict) else None)):
        if value is not None and not (_integer(value) and value >= 1):
            fail(path)
    # R2 확장: 포트폴리오 위험 한도(값이 있으면 enabled 와 무관하게 범위를 본다).
    for path, ok in (('max_open_positions', lambda n: _integer(n) and n >= 1),
                     ('daily_loss_limit_pct', lambda n: _number(n) and 0 < n <= 100),
                     ('max_drawdown_limit_pct', lambda n: _number(n) and 0 < n <= 100),
                     ('min_cash_reserve_pct', lambda n: _number(n) and 0 <= n < 100)):
        if risk.get(path) is not None and not ok(risk[path]):
            fail(path)
    vt = risk.get('volatility_target')
    if vt is not None:
        if not isinstance(vt, dict) or not isinstance(vt.get('enabled'), bool):
            fail('volatility_target.enabled')
        for path, ok in (('target_annual_pct', lambda n: _number(n) and n > 0),
                         ('lookback_bars', lambda n: _integer(n) and n >= 3),
                         ('max_scale', lambda n: _number(n) and n > 0)):
            if vt.get(path) is not None and not ok(vt[path]):
                fail(f'volatility_target.{path}')
            if vt['enabled'] is True and vt.get(path) is None:
                fail(f'volatility_target.{path}')
    for block in ('stop_loss', 'take_profit', 'trailing_stop'):
        config = risk.get(block) if isinstance(risk.get(block), dict) else {}
        if config.get('atr_period') is not None and not (_integer(config['atr_period']) and config['atr_period'] >= 1):
            fail(f'{block}.atr_period')


# 단일 정의: contracts/strategy/defaults.json. 운영 이미지는 저장소 루트 계약 폴더를 담지 않아
# 상수로 두고, 계약 시험(tests/test_defaults_contract.py)이 파일과 100% 일치를 강제한다.
STOP_LOSS_BASIS_DEFAULT = 'entry_pct'
STOP_LOSS_BASIS_ALIASES = {'entry_pct': 'entry_pct', 'equity_pct': 'equity_pct', 'capital_pct': 'equity_pct', 'account_pct': 'equity_pct'}
POSITION_SIZING_ALIASES = {
    'equity_pct': 'equity_pct', 'capital_pct': 'equity_pct', 'cash_pct': 'cash_pct', 'available_cash_pct': 'cash_pct',
    'fixed_cash': 'fixed_cash', 'fixed_amount': 'fixed_cash', 'fixed_qty': 'fixed_qty', 'fixed_quantity': 'fixed_qty',
    'risk_pct': 'risk_pct', 'atr_risk': 'atr_risk',
}


def _canonical(table, raw):
    return table.get(raw.strip().lower()) if isinstance(raw, str) else None


def canonical_sizing_basis(raw):
    return _canonical(POSITION_SIZING_ALIASES, raw)


def canonical_stop_loss_basis(raw):
    return _canonical(STOP_LOSS_BASIS_ALIASES, raw)


def _positive_finite(value):
    return _number(value) and value > 0


def normalize_strategy_order(strategy):
    """O1: strategy.order 정규화(대소문자·공백)와 검사. 생략·None 은 기존 market 동작 그대로다.

    오류는 `ORDER_FIELD_INVALID: strategy.order.<필드>`(Rust·TS 와 같은 규칙)로 필드를 가리킨다.
    """
    order = strategy.get('order') if isinstance(strategy, dict) else None
    if order is None:
        return

    def invalid(field):
        raise ValueError(f'ORDER_FIELD_INVALID: strategy.order.{field}')

    if not isinstance(order, dict):
        raise ValueError('EXECUTION_TYPE_MISMATCH: strategy.order: expected mapping')
    known_keys(order, 'type offset_pct offset_ticks time_in_force', 'strategy.order')
    for key, upper in (('type', False), ('time_in_force', True)):
        if key in order:
            if not isinstance(order[key], str):
                invalid(key)
            text = order[key].strip()
            order[key] = text.upper() if upper else text.lower()
    kind = order.get('type', 'market')
    if kind not in ('market', 'limit', 'stop'):
        invalid('type')
    if 'time_in_force' in order and order['time_in_force'] not in ('BAR', 'DAY'):
        invalid('time_in_force')
    pct, ticks = order.get('offset_pct'), order.get('offset_ticks')
    if 'offset_pct' in order and not (_number(pct) and -20 <= pct <= 20):
        invalid('offset_pct')
    if 'offset_ticks' in order and not (_integer(ticks) and -500 <= ticks <= 500):
        invalid('offset_ticks')
    if 'offset_ticks' in order:
        order['offset_ticks'] = ticks = int(ticks)  # 계약: 2 와 2.0 모두 정수
    if kind == 'market':
        for key in ('offset_pct', 'offset_ticks', 'time_in_force'):
            if key in order:
                invalid(key)
        return
    if 'offset_pct' in order and 'offset_ticks' in order:
        invalid('offset_ticks')
    if kind == 'stop' and (('offset_pct' not in order and 'offset_ticks' not in order) or pct == 0 or ticks == 0):
        invalid('offset_ticks' if 'offset_ticks' in order else 'offset_pct')


def _extended_basis(block, basis):
    """S1 확장 기준(atr·r_multiple). 별칭 표(defaults.json) 밖이라 따로 본다."""
    key = basis.strip().lower() if isinstance(basis, str) else None
    if key == 'atr' and block != 'break_even':
        return 'atr'
    if key == 'r_multiple' and block == 'take_profit':
        return 'r_multiple'
    return None


def validate_sizing_and_risk_blocks(doc):
    """#130: position_sizing·risk.* 블록의 누락·오타를 조용한 기본값 대신 거절한다(Rust·TS 와 같은 규칙)."""
    strategy = doc.get('strategy') if isinstance(doc.get('strategy'), dict) else {}
    sizing = strategy.get('position_sizing')
    if sizing is not None:
        if not isinstance(sizing, dict):
            raise ValueError('EXECUTION_TYPE_MISMATCH: strategy.position_sizing: expected mapping')

        def invalid(field):
            raise ValueError(f'POSITION_SIZING_INVALID: strategy.position_sizing.{field}')

        cash, basis, value = sizing.get('fixed_cash'), sizing.get('basis'), sizing.get('value')
        if cash is not None and not _positive_finite(cash):
            invalid('fixed_cash')
        if basis is not None and canonical_sizing_basis(basis) is None:
            invalid('basis')
        if value is not None and not _positive_finite(value):
            invalid('value')
        # basis 와 value 는 짝이다. fixed_cash 가 있어도 한쪽만 있으면 모순이다.
        if basis is None and (value is not None or cash is None):
            invalid('basis')
        if value is None and basis is not None:
            invalid('value')
        # R2: atr_risk 는 value(≤100)·atr_period·atr_multiplier 모두 필수, 두 ATR 필드는 atr_risk 에서만 허용, fixed_cash 와 혼용 금지.
        period, multiplier = sizing.get('atr_period'), sizing.get('atr_multiplier')
        if canonical_sizing_basis(basis) == 'atr_risk':
            if cash is not None:
                invalid('fixed_cash')
            if value > 100:
                invalid('value')
            if not (_integer(period) and period >= 1):
                invalid('atr_period')
            if not _positive_finite(multiplier):
                invalid('atr_multiplier')
        else:
            if period is not None:
                invalid('atr_period')
            if multiplier is not None:
                invalid('atr_multiplier')
    risk = doc.get('risk') if isinstance(doc.get('risk'), dict) else {}
    for block in ('stop_loss', 'take_profit', 'trailing_stop', 'break_even'):
        config = risk.get(block)
        if not isinstance(config, dict):
            continue
        if config.get('enabled') is None:
            raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.enabled')
        # 존재하지만 bool 이 아닌 값은 이후 구조 검사(EXECUTION_TYPE_MISMATCH, F18 순서)가 거절한다.
        basis = config.get('basis')
        mode = _extended_basis(block, basis)
        if mode is None:
            if basis is not None and canonical_stop_loss_basis(basis) is None:
                raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.basis')
            mode = 'percent'
        for key in ('atr_multiplier', 'r_multiple'):
            if config.get(key) is not None and not _positive_finite(config[key]):
                raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.{key}')
        if config['enabled'] is True:
            if mode == 'atr':
                for key in ('atr_period', 'atr_multiplier'):
                    if config.get(key) is None:
                        raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.{key}')
            elif mode == 'r_multiple':
                stop = risk.get('stop_loss')
                if config.get('r_multiple') is None or not (isinstance(stop, dict) and stop.get('enabled') is True):
                    raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.r_multiple')
            elif config.get('percent') is None:
                raise ValueError(f'RISK_FIELD_INVALID: risk.{block}.percent')
    cooldown = risk.get('reentry_cooldown')
    if isinstance(cooldown, dict):
        if cooldown.get('enabled') is True and cooldown.get('bars') is None:
            raise ValueError('RISK_FIELD_INVALID: risk.reentry_cooldown.bars')
        if cooldown.get('after') is not None and cooldown['after'] not in ('any_exit', 'loss_exit'):
            raise ValueError('RISK_FIELD_INVALID: risk.reentry_cooldown.after')


def validate_graph_risk_nodes(doc):
    """#130: 나가는 간선이 있는 그래프 risk 노드는 짝이 되는 설정이 있어야 한다. 표시용 risk_rules(나가는 간선 없음)는 제외."""
    strategy = doc.get('strategy') if isinstance(doc.get('strategy'), dict) else {}
    graph = strategy.get('graph') if isinstance(strategy.get('graph'), dict) else {}
    risk = doc.get('risk') if isinstance(doc.get('risk'), dict) else {}
    sources = {e.get('source') for e in (graph.get('edges') or []) if isinstance(e, dict)}

    def enabled(block):
        return isinstance(block, dict) and block.get('enabled') is True and (
            block.get('percent') is not None or str(block.get('basis', '')).strip().lower() in ('atr', 'r_multiple'))

    def non_empty(value):
        return isinstance(value, str) and value.strip() != ''

    for node in graph.get('nodes') or []:
        if not isinstance(node, dict) or node.get('kind') != 'risk' or node.get('id') not in sources:
            continue
        data = node.get('data') if isinstance(node.get('data'), dict) else {}
        rule = data['rule'].strip() if non_empty(data.get('rule')) else None
        paired = False
        if rule in ('stop_loss', 'take_profit', 'trailing_stop', 'break_even'):
            paired = enabled(risk.get(rule))
        elif rule == 'time_stop':
            ts = risk.get('time_stop') if isinstance(risk.get('time_stop'), dict) else {}
            paired = (
                (_number(data.get('max_bars')) and data['max_bars'] >= 1)
                or (_number(ts.get('max_bars')) and ts['max_bars'] >= 1)
                or (_number(ts.get('max_days')) and ts['max_days'] >= 1)
            )
        elif rule == 'time_window_guard':
            paired = non_empty(data.get('after')) or non_empty(data.get('before'))
        if not paired:
            raise ValueError(f"RISK_NODE_CONFIG_MISSING: strategy.graph.nodes.{node.get('id')}: rule={rule or '<missing>'}")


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


OPERATOR_ALIASES = {
    'greater_than': 'greater_than', '>': 'greater_than', 'gt': 'greater_than',
    'less_than': 'less_than', '<': 'less_than', 'lt': 'less_than',
    'greater_equal': 'greater_equal', '>=': 'greater_equal', 'gte': 'greater_equal',
    'less_equal': 'less_equal', '<=': 'less_equal', 'lte': 'less_equal',
    'equal': 'equal', 'equals': 'equal', '==': 'equal', 'not_equal': 'not_equal', '!=': 'not_equal',
    'cross_above': 'cross_above', 'crosses_above': 'cross_above', 'crossover': 'cross_above', 'indicator_cross_above': 'cross_above',
    'cross_below': 'cross_below', 'crosses_below': 'cross_below', 'crossunder': 'cross_below', 'indicator_cross_below': 'cross_below', 'breaks': 'breaks',
    'between': 'between', 'rising': 'rising', 'falling': 'falling',
}


def _canonical_operator(value):
    return OPERATOR_ALIASES.get(value.strip().lower()) if isinstance(value, str) else None


def operator_normalization(value, path):
    normalized = _canonical_operator(value)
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
NODE_DATA_KEYS_BY_KIND = {'trigger': 'mode trigger open close', 'indicator': 'mode alias indicator_id params output benchmark_target series_target series_timeframe candle_reference candle_offset_bars param_group', 'condition': 'mode expression operator compare_scalar compare_operation logic condition_count series_target series_timeframe candle_reference candle_offset_bars left_type left_value left_price_field left_indicator_alias left_output left_fundamental_field left_session_field left_event_field left_series_target left_series_timeframe right_type right_value right_price_field right_indicator_alias right_output right_fundamental_field right_session_field right_event_field right_series_target right_series_timeframe left_calendar_field right_calendar_field low_type low_value low_price_field low_indicator_alias low_output low_fundamental_field low_session_field low_event_field low_series_target low_series_timeframe low_calendar_field high_type high_value high_price_field high_indicator_alias high_output high_fundamental_field high_session_field high_event_field high_series_target high_series_timeframe high_calendar_field negate temporal_kind temporal_bars lookback_bars slope_bars', 'state': 'state_action variable write_expression write_mode state', 'action': 'mode action size_mode size_value sizing_basis sizing_value', 'risk': 'rule anchor max_bars after before', 'flow': 'flow position_states position_state bars'}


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
    normalize_strategy_order(strategy)
    for name, definition in strategy.get('params', {}).items():
        path = f'strategy.params.{name}'
        known_keys(definition, 'default type options min max step title label description runtime_input group', path)
        boolean_fields(definition, 'runtime_input', path)
        for i, option in enumerate(definition.get('options', [])):
            known_keys(option, 'value label', f'{path}.options[{i}]')
    for stage in ('entry', 'trading', 'exit'):
        group = strategy.get(stage)
        if isinstance(group, dict):
            normalize_stage_group(group, f'strategy.{stage}', 1, 'OR' if stage == 'exit' else 'AND')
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
        if kind == 'condition':
            boolean_fields(data, 'negate', path)
        if 'operator' in data:
            data['operator'] = operator_normalization(data['operator'], path + '.operator')
        for key in ('series_timeframe', 'left_series_timeframe', 'right_series_timeframe', 'low_series_timeframe', 'high_series_timeframe'):
            if key in data:
                timeframe_normalization(data[key], path + '.' + key)
    watch = doc.get('watch_bot') or {}
    if 'signal_timeframe' in watch:
        timeframe_normalization(watch['signal_timeframe'], 'watch_bot.signal_timeframe')
    validate_sizing_and_risk_blocks(doc)
    validate_graph_risk_nodes(doc)
    return doc


MAX_CONDITION_GROUP_DEPTH = 4
_PARAM_REF = re.compile(r'\$(?:params\.)?[A-Za-z_][A-Za-z0-9_]*')


def normalize_stage_group(group, path, depth, default_logic=None):
    """Recursive stage group normalization; root stage group is depth 1."""
    if depth > MAX_CONDITION_GROUP_DEPTH:
        raise ValueError(f'CONDITION_GROUP_DEPTH_EXCEEDED: {path}')
    if default_logic is not None:
        group.setdefault('logic', default_logic)
    boolean_fields(group, 'negate', path)
    for i, condition in enumerate(group.get('conditions') or []):
        if not isinstance(condition, dict):
            continue
        cpath = f'{path}.conditions[{i}]'
        indicator_output_normalization(condition, cpath)
        validate_comparison(condition, cpath)
        if 'operator' in condition:
            condition['operator'] = operator_normalization(condition['operator'], cpath + '.operator')
        if 'series_timeframe' in condition:
            timeframe_normalization(condition['series_timeframe'], cpath + '.series_timeframe')
    for i, child in enumerate(group.get('groups') or []):
        if isinstance(child, dict):
            normalize_stage_group(child, f'{path}.groups[{i}]', depth + 1, 'AND')


def _bars_valid(value, minimum):
    if isinstance(value, str):
        return _PARAM_REF.fullmatch(value) is not None
    return _integer(value) and minimum <= value <= 2000


def _present(condition, *keys):
    return any(condition.get(k) is not None for k in keys)


def validate_comparison(condition, path):
    if condition.get('negate') is not None:  # model_dump() 는 없는 값을 None 으로 채운다
        boolean_fields(condition, 'negate', path)
    operator = _canonical_operator(condition.get('operator'))
    if condition.get('candlestick') is not None or condition.get('empty_group'):
        if condition.get('candlestick') is not None:
            if _present(condition, 'compare_low', 'compare_high', 'compare_low_output', 'compare_high_output'):
                raise ValueError(f'BETWEEN_BOUNDS_UNEXPECTED: {path}')
            if _present(condition, 'lookback_bars'):
                raise ValueError(f'TREND_LOOKBACK_UNEXPECTED: {path}')
            if _present(condition, 'slope_bars'):
                raise ValueError(f'SLOPE_BARS_INVALID: {path}')
            validate_temporal(condition, path)
        return
    if operator == 'between':
        if not _present(condition, 'compare_low') or not _present(condition, 'compare_high'):
            raise ValueError(f'BETWEEN_BOUNDS_MISSING: {path}')
        if _present(condition, 'compare_to', 'value'):
            raise ValueError(f'RHS_AMBIGUOUS: {path}')
        if _present(condition, 'compare_scalar', 'compare_operation'):
            raise ValueError(f'BETWEEN_SCALAR_UNSUPPORTED: {path}')
        low, high = condition['compare_low'], condition['compare_high']
        if _number(low) and _number(high) and low > high:
            raise ValueError(f'BETWEEN_BOUNDS_INVALID: {path}')
        if _present(condition, 'lookback_bars'):
            raise ValueError(f'TREND_LOOKBACK_UNEXPECTED: {path}')
    elif operator in ('rising', 'falling'):
        if not _present(condition, 'lookback_bars') or not _bars_valid(condition['lookback_bars'], 2):
            raise ValueError(f'TREND_LOOKBACK_INVALID: {path}')
        if _present(condition, 'compare_to', 'value', 'compare_low', 'compare_high', 'compare_low_output', 'compare_high_output', 'compare_scalar', 'compare_operation'):
            raise ValueError(f'RHS_UNEXPECTED: {path}')
    else:
        if _present(condition, 'compare_low', 'compare_high', 'compare_low_output', 'compare_high_output'):
            raise ValueError(f'BETWEEN_BOUNDS_UNEXPECTED: {path}')
        if _present(condition, 'lookback_bars'):
            raise ValueError(f'TREND_LOOKBACK_UNEXPECTED: {path}')
        validate_rhs(condition, path)
    if _present(condition, 'slope_bars') and not _bars_valid(condition['slope_bars'], 2):
        raise ValueError(f'SLOPE_BARS_INVALID: {path}')
    validate_temporal(condition, path)


def validate_temporal(condition, path):
    temporal = condition.get('temporal')
    if temporal is None:
        return
    if (not isinstance(temporal, dict) or set(temporal) != {'kind', 'bars'}
            or temporal['kind'] not in ('within_bars', 'consecutive_bars') or not _bars_valid(temporal['bars'], 1)):
        raise ValueError(f'TEMPORAL_INVALID: {path}')


def validate_rhs(condition, path):
    rhs = [k for k in ('compare_to', 'value') if condition.get(k) is not None]
    if len(rhs) == 2:
        raise ValueError(f'RHS_AMBIGUOUS: {path}')
    if not rhs:
        raise ValueError(f'RHS_MISSING: {path}')
    scalar, operation = condition.get('compare_scalar'), condition.get('compare_operation')
    if (operation is not None and (scalar is None or operation not in ('mul', 'div', 'add', 'sub'))
            or scalar is not None and (isinstance(scalar, bool) or not isinstance(scalar, (int, float)) or not math.isfinite(scalar))):
        raise ValueError(f'COMPARE_OPERATION_INVALID: {path}')
    if operation == 'div' and scalar == 0:
        raise ValueError(f'COMPARE_DIV_ZERO: {path}')
