"""U1 document checks only. No indicator evaluation, broker, or candle data."""
import os
from pathlib import Path

import pytest
import yaml
from kis_backtest.file.loader import StrategyFileLoader
from kis_backtest.file.saver import StrategyFileSaver

FIXTURES = Path(__file__).resolve().parents[4] / 'contracts/strategy/fixtures'
NAMES = ('F01-basic-roundtrip', 'F04-indicator-references', 'F08-legacy-stage')


def semantic_tree(model):
    tree = model.model_dump(mode='json', exclude_none=True)
    # Schema-declared defaults; no value/label/operator/param coercion.
    for stage in ('entry', 'trading', 'exit'):
        for condition in tree['strategy'].get(stage, {}).get('conditions', []):
            condition.setdefault('series_target', 'self')
            condition.setdefault('candle_reference', 'last_closed')
    return tree


@pytest.mark.parametrize('name', NAMES)
def test_document_roundtrip(name, tmp_path):
    original = StrategyFileLoader.load(FIXTURES / f'{name}.kis.yaml')
    saved = StrategyFileSaver.save(original, tmp_path / f'{name}.kis.yaml')
    reloaded = StrategyFileLoader.load(saved)
    assert semantic_tree(original) == semantic_tree(reloaded)
    assert original.version == '1.2'
    if name.startswith('F01'):
        # The saver also accepts the legacy runtime projection; strict keys must
        # not reject its redundant internal event/operator representation.
        projected = StrategyFileSaver.to_yaml_string(original.to_strategy_definition())
        assert StrategyFileLoader.load_from_string(projected).strategy.id == original.strategy.id
    if name.startswith('F04'):
        assert original.strategy.state.scope == 'per_symbol'  # 1.2: F04 scope strategy → per_symbol
        assert original.strategy.indicators[0].alias == 'sma_1'
        assert original.strategy.exit.conditions[0].output == 'bear'
        assert original.strategy.params['choice']['type'] == 'select'
    if output := os.environ.get('P6_ROUNDTRIP_DIR'):
        StrategyFileSaver.save(original, Path(output) / f'python-{name}.kis.yaml')
        if os.environ.get('P6_CROSS_CHECK'):
            for source in ('rust', 'builder'):
                cross = StrategyFileLoader.load(Path(output) / f'{source}-{name}.kis.yaml')
                expected, actual = semantic_tree(original), semantic_tree(cross)
                if name.startswith('F08') and source == 'builder':
                    # F08 explicitly permits creation of a bar_close marker and canvas.
                    graph = actual['strategy'].pop('graph')
                    assert graph['entry_trigger'] == 'bar_close'
                    assert graph['entrypoints'] == [{'id': 'trigger_bar_close', 'trigger': 'bar_close'}]
                    assert len(graph['nodes']) == 1 and graph['nodes'][0]['kind'] == 'trigger'
                    assert graph['nodes'][0]['data']['trigger'] == 'bar_close'
                    assert graph['edges'] == []
                    assert actual['strategy'].pop('builder_mode') == 'stage_builder'
                    assert set(actual.pop('ui')['canvas']['positions']) == {'trigger_bar_close'}
                assert actual == expected, (source, name)


@pytest.mark.parametrize(('extra', 'code'), [
    ({'output': 'signal', 'indicator_output': 'histogram'}, 'OUTPUT_ALIAS_CONFLICT'),
    ({'typo': True}, 'UNKNOWN_EXECUTION_KEY'),
    ({'operator': 'greater_than_or_equal'}, 'OPERATOR_UNSUPPORTED'),
])
def test_document_errors(extra, code):
    doc = yaml.safe_load((FIXTURES / 'F01-basic-roundtrip.kis.yaml').read_text())
    doc['strategy']['entry']['conditions'][0].update(extra)
    with pytest.raises(ValueError, match=code):
        StrategyFileLoader.load_from_string(yaml.safe_dump(doc))
