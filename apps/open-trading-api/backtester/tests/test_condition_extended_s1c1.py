"""BT #79-C1: nested groups, negate, between, temporal, trend/slope, weekday — document normalization, param binding, LEAN refusal."""
import copy

import pytest
import yaml

from kis_backtest.core.param_resolver import resolve_document
from kis_backtest.file.normalization import normalize_document
from lean_backend.strategy_support import collect_lean_unsupported_strategy_features

BASE = {
    'version': '1.2',
    'metadata': {'name': 'ext'},
    'strategy': {
        'indicators': [{'id': 'rsi', 'alias': 'rsi_1', 'params': {'period': 14}}],
        'entry': {'logic': 'AND', 'conditions': [{'indicator': 'rsi_1', 'operator': '>', 'value': 30}]},
        'exit': {'conditions': [{'indicator': 'rsi_1', 'operator': '<', 'value': 70}]},
    },
}


def doc_with(condition=None, entry=None):
    doc = copy.deepcopy(BASE)
    if condition is not None:
        doc['strategy']['entry']['conditions'] = [condition]
    if entry is not None:
        doc['strategy']['entry'] = entry
    return doc


def nested(depth):
    group = {'conditions': [{'indicator': 'rsi_1', 'operator': '>', 'value': 1}]}
    for _ in range(depth - 1):
        group = {'conditions': [], 'groups': [group]}
    return group


@pytest.mark.parametrize('condition, code', [
    ({'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 30}, 'BETWEEN_BOUNDS_MISSING'),
    ({'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 30, 'compare_high': 70, 'value': 1}, 'RHS_AMBIGUOUS'),
    ({'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 30, 'compare_high': 70, 'compare_scalar': 2}, 'BETWEEN_SCALAR_UNSUPPORTED'),
    ({'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 70, 'compare_high': 30}, 'BETWEEN_BOUNDS_INVALID'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'compare_low': 1}, 'BETWEEN_BOUNDS_UNEXPECTED'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'lookback_bars': 3}, 'TREND_LOOKBACK_UNEXPECTED'),
    ({'indicator': 'rsi_1', 'operator': 'rising'}, 'TREND_LOOKBACK_INVALID'),
    ({'indicator': 'rsi_1', 'operator': 'falling', 'lookback_bars': 1}, 'TREND_LOOKBACK_INVALID'),
    ({'indicator': 'rsi_1', 'operator': 'rising', 'lookback_bars': 3, 'value': 1}, 'RHS_UNEXPECTED'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'slope_bars': 1}, 'SLOPE_BARS_INVALID'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'temporal': {'kind': 'within_bars', 'bars': 0}}, 'TEMPORAL_INVALID'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'temporal': {'kind': 'sometimes', 'bars': 3}}, 'TEMPORAL_INVALID'),
    ({'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'negate': 'yes'}, 'EXECUTION_TYPE_MISMATCH'),
    ({'candlestick': 'doji_1', 'compare_low': 1}, 'BETWEEN_BOUNDS_UNEXPECTED'),
    ({'candlestick': 'doji_1', 'slope_bars': 3}, 'SLOPE_BARS_INVALID'),
])
def test_condition_rules_reject_with_path(condition, code):
    with pytest.raises(ValueError, match=rf'^{code}: .*strategy\.entry\.conditions\[0\]'):
        normalize_document(doc_with(condition))


def test_valid_extended_conditions_normalize():
    conditions = [
        {'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 30, 'compare_high': '$hi', 'negate': True,
         'temporal': {'kind': 'consecutive_bars', 'bars': '$n'}},
        {'indicator': 'rsi_1', 'operator': 'Rising', 'lookback_bars': '$n', 'slope_bars': 5},
        {'candlestick': 'doji_1', 'negate': True, 'temporal': {'kind': 'within_bars', 'bars': 3}},
        {'indicator': 'weekday', 'operator': 'equal', 'value': 5},
    ]
    out = normalize_document(doc_with(entry={'conditions': conditions}))
    assert out['strategy']['entry']['conditions'][1]['operator'] == 'rising'


def test_nested_group_depth_limit_and_path():
    normalize_document(doc_with(entry=nested(4)))
    with pytest.raises(ValueError, match=r'^CONDITION_GROUP_DEPTH_EXCEEDED: strategy\.entry\.groups\[0\]\.groups\[0\]\.groups\[0\]\.groups\[0\]$'):
        normalize_document(doc_with(entry=nested(5)))
    bad = {'conditions': [], 'groups': [{'conditions': [{'indicator': 'rsi_1', 'operator': 'between'}]}]}
    with pytest.raises(ValueError, match=r'^BETWEEN_BOUNDS_MISSING: strategy\.entry\.groups\[0\]\.conditions\[0\]$'):
        normalize_document(doc_with(entry=bad))
    with pytest.raises(ValueError, match=r'^EXECUTION_TYPE_MISMATCH: strategy\.entry\.groups\[0\]\.negate: expected boolean$'):
        normalize_document(doc_with(entry={'conditions': [], 'groups': [{'negate': 1, 'conditions': []}]}))


def test_graph_condition_node_keys():
    doc = doc_with()
    doc['strategy']['graph'] = {'nodes': [{'id': 'c', 'kind': 'condition', 'data': {
        'low_series_timeframe': '1m', 'high_value': 3, 'negate': True, 'temporal_kind': 'within_bars', 'temporal_bars': 2}}]}
    normalize_document(doc)
    doc['strategy']['graph']['nodes'][0]['data']['high_series_timeframe'] = '7x'
    with pytest.raises(ValueError, match='TIMEFRAME_UNSUPPORTED'):
        normalize_document(doc)


def test_param_binding_in_nested_groups_and_range_checks():
    def build(n, lookback):
        doc = doc_with(entry={'conditions': [], 'groups': [{'conditions': [{'indicator': 'rsi_1', 'operator': 'between',
                              'compare_low': '$lo', 'compare_high': '$hi', 'slope_bars': '$lb',
                              'temporal': {'kind': 'within_bars', 'bars': '$n'}}]}]})
        doc['strategy']['params'] = {'lo': {'default': 20}, 'hi': {'default': 60}, 'n': {'default': n}, 'lb': {'default': lookback}}
        return doc
    resolved, _ = resolve_document(build(3, 4))
    cond = resolved['strategy']['entry']['groups'][0]['conditions'][0]
    assert (cond['compare_low'], cond['compare_high'], cond['slope_bars'], cond['temporal']['bars']) == (20, 60, 4, 3)
    for n, lookback in ((0, 4), (2001, 4), (3, 1), (3, 2001)):
        with pytest.raises(ValueError, match='PARAM_TYPE_MISMATCH'):
            resolve_document(build(n, lookback))


@pytest.mark.parametrize('condition', [
    {'indicator': 'rsi_1', 'operator': 'between', 'compare_low': 1, 'compare_high': 2},
    {'indicator': 'rsi_1', 'operator': 'rising', 'lookback_bars': 3},
    {'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'negate': True},
    {'indicator': 'rsi_1', 'operator': '>', 'value': 1, 'temporal': {'kind': 'within_bars', 'bars': 2}},
    {'indicator': 'weekday', 'operator': 'equal', 'value': 5},
])
def test_lean_refuses_extended_conditions_and_groups(condition):
    document = doc_with(condition)
    reasons = collect_lean_unsupported_strategy_features(yaml.safe_dump(document))
    assert reasons == ['LEAN_EXTENDED_CONDITION_UNSUPPORTED: strategy.entry.conditions[0]']
    grouped = doc_with(entry={'conditions': [], 'groups': [{'conditions': [BASE['strategy']['entry']['conditions'][0]]}]})
    assert collect_lean_unsupported_strategy_features(yaml.safe_dump(grouped)) == ['LEAN_EXTENDED_CONDITION_UNSUPPORTED: strategy.entry']


def test_lean_ignores_metadata_text_and_plain_conditions():
    document = copy.deepcopy(BASE)
    document['metadata']['note'] = 'uses between and weekday, negate: true'
    assert collect_lean_unsupported_strategy_features(yaml.safe_dump(document)) == []


def test_lean_refuses_weekday_as_value_or_bound_param():
    literal = doc_with({'indicator': 'rsi_1', 'operator': 'equal', 'value': 'weekday'})
    assert collect_lean_unsupported_strategy_features(yaml.safe_dump(literal)) == ['LEAN_EXTENDED_CONDITION_UNSUPPORTED: strategy.entry.conditions[0]']
    bound = doc_with({'indicator': '$day', 'operator': 'equal', 'value': 5})
    bound['strategy']['params'] = {'day': {'type': 'string', 'default': 'weekday'}}
    assert collect_lean_unsupported_strategy_features(yaml.safe_dump(bound)) == ['LEAN_EXTENDED_CONDITION_UNSUPPORTED: strategy.entry.conditions[0]']
