"""Frozen strategy contract artifacts must exist and match the manifest bytes."""

import hashlib
import json
import ast
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CONTRACT = ROOT / "contracts/strategy"


def test_strategy_manifest_files_exist_and_match_sha256():
    manifest = json.loads((CONTRACT / "manifest.json").read_text(encoding="utf-8"))
    for relative, expected in manifest["files"].items():
        path = CONTRACT / relative
        assert path.is_file(), relative
        assert hashlib.sha256(path.read_bytes()).hexdigest() == expected, relative
    for fixture in manifest["fixtures"]:
        if fixture["path"] is not None:
            assert (CONTRACT / fixture["path"]).is_file(), fixture["id"]


def test_graph_node_kind_tables_match_canonical_schema():
    schema = json.loads((CONTRACT / "kis-strategy.schema.json").read_text())
    expected = schema["$defs"]["node_data"]["x-kind-keys"]
    assert set().union(*(set(keys.split()) for keys in expected.values())) == set(schema["$defs"]["node_data"]["properties"])
    base = ROOT / "apps/open-trading-api"
    py = ast.parse((base / "backtester/kis_backtest/file/normalization.py").read_text())
    actual = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "NODE_DATA_KEYS_BY_KIND" for t in node.targets))
    assert actual == expected
    ts = (base / "strategy_builder/frontend/src/lib/builder/yamlNormalization.ts").read_text()
    assert json.loads(re.search(r'NODE_DATA_KEYS_BY_KIND: Record<string, string> = (\{.*?\});', ts, re.S)[1]) == expected
    rust = (base / "core-engine-rust/src/parser_normalization.rs").read_text().split("pub(crate) fn node_data_keys", 1)[1].split("fn default_normalization", 1)[0]
    assert dict(re.findall(r'"(\w+)" => Ok\("([^"]+)"\)', rust)) == expected

    # The compatibility exception has the same explicit three-key set everywhere.
    expected_legacy = schema["x-normalization"]["legacy_candlestick_decoration_normalization"]["remove_keys"]
    actual_legacy = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "LEGACY_CANDLESTICK_DECORATION_KEYS" for t in node.targets))
    assert list(actual_legacy) == expected_legacy
    assert json.loads(re.search(r'LEGACY_CANDLESTICK_DECORATION_KEYS = (\[.*?\]);', ts)[1]) == expected_legacy
    rust_source = (base / "core-engine-rust/src/parser_normalization.rs").read_text()
    assert json.loads(re.search(r'LEGACY_CANDLESTICK_DECORATION_KEYS: \[&str; 3\] =\s*(\[.*?\]);', rust_source)[1]) == expected_legacy


    expected_builder = schema["x-normalization"]["legacy_builder_decoration_normalization"]["remove_keys_by_kind"]
    actual_builder = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "LEGACY_BUILDER_DECORATION_KEYS" for t in node.targets))
    assert actual_builder == expected_builder
    assert json.loads(re.search(r'LEGACY_BUILDER_DECORATION_KEYS: Record<string, string> = (\{.*?\});', ts, re.S)[1]) == expected_builder
    rust_builder = rust_source.split("pub(crate) fn legacy_builder_decoration_keys", 1)[1].split("pub(crate) fn node_data_keys", 1)[0]
    assert dict(re.findall(r'"(\w+)" => "([^"]+)"', rust_builder)) == expected_builder
    manifest = json.loads((CONTRACT / "manifest.json").read_text())
    assert manifest["normalization"]["legacy_builder_decoration_normalization"] == schema["x-normalization"]["legacy_builder_decoration_normalization"]
