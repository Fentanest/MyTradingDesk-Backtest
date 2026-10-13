import copy
import json
from pathlib import Path

import pytest
from kis_backtest.file.schema import KisStrategyFile


def test_u7_legacy_candlestick_decoration_removed_before_validation():
    root = Path(__file__).resolve().parents[4]
    document = json.loads((root / "contracts/strategy/fixtures/U7-legacy-candlestick-decoration.json").read_text())["document"]
    model = KisStrategyFile.model_validate(document)
    assert model.strategy.graph.nodes[3].data == {
        "mode": "expression", "expression": "state.anchor == 0 && close > 100",
    }
    document["strategy"]["graph"]["nodes"][3]["data"]["typo"] = True
    with pytest.raises(ValueError, match=r"UNKNOWN_EXECUTION_KEY: strategy.graph.nodes\[3\].data.typo"):
        KisStrategyFile.model_validate(document)


def test_u7_node_data_rejects_unknown_and_wrong_kind_keys():
    root = Path(__file__).resolve().parents[4]
    document = json.loads((root / "contracts/strategy/fixtures/F10-state-graph.json").read_text())["document"]
    KisStrategyFile.model_validate(document)
    for key in ("typo", "write_expression"):
        invalid = copy.deepcopy(document)
        invalid["strategy"]["graph"]["nodes"][0]["data"][key] = "close"
        with pytest.raises(ValueError, match=rf"UNKNOWN_EXECUTION_KEY: strategy.graph.nodes\[0\].data.{key}"):
            KisStrategyFile.model_validate(invalid)


def test_u7_legacy_builder_presets_and_saved_graphs():
    import yaml
    from kis_backtest.core.param_resolver import resolve_document
    root = Path(__file__).resolve().parents[4]
    spec = json.loads((root / "contracts/strategy/fixtures/U7-legacy-builder-decoration.json").read_text())
    assert len(spec["cases"]) == 8
    for case in spec["cases"]:
        document = yaml.safe_load(case["yaml"])
        resolved, _ = resolve_document(document)
        assert resolved["strategy"]["state"] == document["strategy"]["state"]
        model = KisStrategyFile.model_validate(document)
        for node in model.strategy.graph.nodes:
            expected = case["expected"]["yaml"]["plan"]["nodes"][node.id]["data"]
            # The stage compiler rebuilds triggers; file normalization preserves mode.
            if case["source"] == "builtin" and node.kind == "trigger":
                expected = {**expected, "mode": "trigger"}
            assert node.data == expected, case["id"]
