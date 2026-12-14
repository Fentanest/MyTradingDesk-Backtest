"""U3 LEAN capability boundary; contracts/strategy/semantics.md is authoritative."""
import yaml
from kis_backtest.core.param_resolver import resolve_document
from kis_backtest.file.loader import StrategyYamlLoader


def _walk(value, path):
    if isinstance(value, dict):
        yield path, value
        for key, child in value.items():
            yield from _walk(child, f'{path}.{key}')
    elif isinstance(value, list):
        for index, child in enumerate(value):
            yield from _walk(child, f'{path}[{index}]')


_EXTENDED_CONDITION_KEYS = ('compare_low', 'compare_high', 'temporal', 'lookback_bars', 'slope_bars')


def _extended_condition_paths(stage, section):
    """Rich-condition syntax only the Rust engine executes: nested groups, negate, between/rising/falling, trend/window keys, weekday."""
    for path, mapping in _walk(stage, section):
        found = bool(mapping.get('groups')) or mapping.get('negate') is True
        found = found or str(mapping.get('operator', '')).strip().lower() in ('between', 'rising', 'falling')
        found = found or any(mapping.get(key) is not None for key in _EXTENDED_CONDITION_KEYS)
        found = found or any(isinstance(mapping.get(key), str) and mapping[key].strip().lower() == 'weekday'
                             for key in ('indicator', 'compare_to', 'value', 'compare_low', 'compare_high'))
        if found:
            yield path


def _stage_marker(strategy):
    graph = strategy.get('graph')
    if strategy.get('builder_mode') != 'stage_builder' or not isinstance(graph, dict):
        return False
    if set(graph) - {'entry_trigger', 'entrypoints', 'nodes', 'edges'}:
        return False
    points, nodes = graph.get('entrypoints'), graph.get('nodes')
    if graph.get('entry_trigger') != 'bar_close' or graph.get('edges') != []:
        return False
    if not isinstance(points, list) or not isinstance(nodes, list) or len(points) != 1 or len(nodes) != 1:
        return False
    point, node = points[0], nodes[0]
    if not isinstance(point, dict) or not isinstance(node, dict):
        return False
    data = node.get('data')
    return (set(point) == {'id', 'trigger'} and isinstance(point.get('id'), str)
            and bool(point['id'].strip()) and point['trigger'] == 'bar_close'
            and node.get('id') == point['id'] and node.get('kind') == 'trigger'
            and not set(node) - {'id', 'kind', 'title', 'subtitle', 'description', 'position', 'data'}
            and isinstance(data, dict) and not set(data) - {'mode', 'trigger'}
            and data.get('mode', 'trigger') == 'trigger' and data.get('trigger') == 'bar_close')


def validate_lean_document(strategy_yaml, request_fields=None):
    """Contract 1.2 reading order before LEAN acceptance checks.

    Document errors (version, removed risk keys, structure, RISK_FIELD_INVALID,
    STATE_SEMANTICS_UNRESOLVED) come first; then LEAN_PROTECT_LEDGER_UNSUPPORTED,
    ahead of every other LEAN acceptance check (market context, graph, state, ...).
    """
    from kis_backtest.core.risk_policy import (
        apply_request,
        lean_protect_ledger_path,
        protect_ledger_refusal,
    )
    from kis_backtest.file.schema import KisStrategyFile
    raw = yaml.load(strategy_yaml, Loader=StrategyYamlLoader) or {}
    if not isinstance(raw, dict):
        return
    document = apply_request(raw, request_fields or {})
    KisStrategyFile.model_validate(document)
    path = lean_protect_ledger_path(document.get('risk'), document.get('strategy'))
    if path:
        raise ValueError(protect_ledger_refusal(path))


def collect_lean_unsupported_strategy_features(strategy_yaml, param_overrides=None):
    """Return canonical reason + input path, without treating editor text as execution."""
    raw = yaml.load(strategy_yaml, Loader=StrategyYamlLoader) or {}
    strategy = raw.get('strategy') if isinstance(raw, dict) else None
    if not isinstance(strategy, dict):
        return []  # The document loader owns schema errors.
    unsupported = []
    for key, code in [('trading', 'LEAN_TRADING_UNSUPPORTED'), ('state', 'LEAN_STATE_UNSUPPORTED')]:
        if strategy.get(key) is not None:
            unsupported.append(f'{code}: strategy.{key}')
    if strategy.get('builder_mode') == 'algorithm_graph' or (strategy.get('graph') is not None and not _stage_marker(strategy)):
        unsupported.append('LEAN_GRAPH_UNSUPPORTED: strategy.graph')
    for section in ('entry', 'trading', 'exit'):
        for path, mapping in _walk(strategy.get(section), f'strategy.{section}'):
            for key in ('action', 'sizing_basis', 'sizing_value'):
                if mapping.get(key) not in (None, ''):
                    unsupported.append(f'LEAN_ACTION_SIZING_UNSUPPORTED: {path}.{key}')
    # O1: 전략 지정가·스톱은 Rust 재생 전용이다(LEAN 은 신호 봉 종가 시장가). 생략·market 은 기존 그대로.
    order = strategy.get('order')
    order_type = order.get('type') if isinstance(order, dict) else None
    if isinstance(order_type, str) and order_type.strip().lower() not in ('', 'market'):
        unsupported.append('LEAN_ORDER_TYPE_UNSUPPORTED: strategy.order.type')
    # Bind historical scope/trigger params before deciding, as the runtime does.
    resolved, _ = resolve_document(raw, param_overrides)
    # Checked on the bound document so a `$param` resolving to `weekday` is refused too.
    for section in ('entry', 'trading', 'exit'):
        for path in _extended_condition_paths(resolved['strategy'].get(section), f'strategy.{section}'):
            unsupported.append(f'LEAN_EXTENDED_CONDITION_UNSUPPORTED: {path}')
    for section in ('entry', 'trading', 'exit', 'graph'):
        for path, mapping in _walk(resolved['strategy'].get(section), f'strategy.{section}'):
            for key in ('entry_trigger', 'trigger', 'indicator', 'compare_to', 'type'):
                value = mapping.get(key)
                if isinstance(value, str) and ((key in ('entry_trigger', 'trigger') and value in ('quote_tick', 'order_fill', 'position_closed'))
                        or (key == 'type' and value == 'event')
                        or (key in ('indicator', 'compare_to') and value.startswith('event.'))):
                    unsupported.append(f'HISTORICAL_EVENT_UNSUPPORTED: {path}.{key}')
    # KIS 투자자 수급 지표는 Rust 캔들 재생 전용이다(LEAN 에는 수급 원천이 없다).
    flow_ids = {'foreign_net_buy', 'inst_net_buy', 'retail_net_buy'}
    declared = resolved['strategy'].get('indicators')
    for item in declared if isinstance(declared, list) else []:
        if isinstance(item, dict) and item.get('id') in flow_ids:
            unsupported.append(f"LEAN_INVESTOR_FLOW_UNSUPPORTED: strategy.indicators.{item.get('alias') or item['id']}")
    for section in ('entry', 'trading', 'exit', 'graph'):
        for path, mapping in _walk(resolved['strategy'].get(section), f'strategy.{section}'):
            for key in ('indicator_id', 'indicator', 'compare_to'):
                if mapping.get(key) in flow_ids:
                    unsupported.append(f'LEAN_INVESTOR_FLOW_UNSUPPORTED: {path}.{key}')
    return unsupported
