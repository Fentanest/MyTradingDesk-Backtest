"""Only static acceptance: no service construction, jobs, candles or workspaces."""
from copy import deepcopy

from lean_backend.strategy_check import check_strategy

SOURCE = 'metadata: {name: Example}\nstrategy: {id: example, entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 0}]}}'
CONTEXT = {'market': 'kr', 'interval': '1m', 'symbols': ['005930'], 'session': 'J',
           'venue': 'krx', 'start_date': '2026-01-01', 'end_date': '2026-02-01'}


def check(source):
    return check_strategy({'yaml': source, 'validation_mode': 'execution', 'context': deepcopy(CONTEXT)})


def test_first_error_and_structure():
    source = f"version: '9'\n{SOURCE}\nrisk: {{adaptive_exit: {{enabled: false}}}}"
    assert check(source)['document']['first_error']['code'] == 'SCHEMA_VERSION_UNSUPPORTED'
    assert check(source.replace("'9'", "'1.2'"))['document']['first_error']['code'] == 'RISK_LEGACY_KEY_REMOVED'
    assert check(SOURCE.replace('name: Example', 'name: [wrong]'))['document']['first_error']['path'] == 'metadata.name'


def test_graph_and_protect_are_valid_documents_but_lean_refuses():
    graph = SOURCE.replace('entry:', 'builder_mode: algorithm_graph, graph: {entrypoints: [{id: start, trigger: bar_close}], nodes: [{id: start, kind: trigger, data: {trigger: bar_close}}], edges: []}, entry:')
    result = check(graph)
    assert result['document']['valid']
    assert result['execution']['status'] == 'unsupported'
    assert result['execution']['first_error']['code'] == 'LEAN_GRAPH_UNSUPPORTED'
    risk = f'{SOURCE}\nrisk: {{profit_protect: {{enabled: true, activation_profit_pct: 5, protect_profit_pct: 2}}}}'
    result = check(risk)
    assert result['document']['valid']
    assert result['execution']['first_error']['code'] == 'LEAN_PROTECT_LEDGER_UNSUPPORTED'


def test_final_params_and_generator_guards():
    source = SOURCE.replace('entry:', 'indicators: [{id: made_up_indicator, alias: mystery}], entry:')
    result = check(source)
    assert result['document']['valid']
    assert result['execution']['status'] == 'unsupported'
    assert check_strategy({'yaml': SOURCE, 'validation_mode': 'execution'})['execution']['status'] == 'needs_context'
