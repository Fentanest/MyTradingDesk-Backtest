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
    actual = {p.relative_to(CONTRACT).as_posix() for p in CONTRACT.rglob("*") if p.is_file() and p.name != "manifest.json"}
    assert set(manifest["files"]) == actual
    for relative, expected in manifest["files"].items():
        path = CONTRACT / relative
        assert path.is_file(), relative
        assert hashlib.sha256(path.read_bytes()).hexdigest() == expected, relative
    for fixture in manifest["fixtures"]:
        if fixture["path"] is not None:
            assert (CONTRACT / fixture["path"]).is_file(), fixture["id"]
    for target in ("backtest", "wts"):
        for fixture in ("F06", "F12"):
            path = manifest["execution_target_fixtures"][target][fixture]
            assert path in manifest["files"]
            assert f".{target}." in path


def test_graph_node_kind_tables_match_canonical_schema():
    schema = json.loads((CONTRACT / "kis-strategy.schema.json").read_text())
    expected = schema["$defs"]["node_data"]["x-kind-keys"]
    assert set().union(*(set(keys.split()) for keys in expected.values())) == set(schema["$defs"]["node_data"]["properties"])
    base = ROOT / "apps/open-trading-api"
    py = ast.parse((base / "backtester/kis_backtest/file/normalization.py").read_text())
    actual = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "NODE_DATA_KEYS_BY_KIND" for t in node.targets))
    assert actual == expected
    rust = (base / "core-engine-rust/src/parser_normalization.rs").read_text().split("pub(crate) fn node_data_keys", 1)[1].split("fn default_normalization", 1)[0]
    assert dict(re.findall(r'"(\w+)" => Ok\("([^"]+)"\)', rust)) == expected

    # The compatibility exception has the same explicit three-key set everywhere.
    expected_legacy = schema["x-normalization"]["legacy_candlestick_decoration_normalization"]["remove_keys"]
    actual_legacy = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "LEGACY_CANDLESTICK_DECORATION_KEYS" for t in node.targets))
    assert list(actual_legacy) == expected_legacy
    rust_source = (base / "core-engine-rust/src/parser_normalization.rs").read_text()
    assert json.loads(re.search(r'LEGACY_CANDLESTICK_DECORATION_KEYS: \[&str; 3\] =\s*(\[.*?\]);', rust_source)[1]) == expected_legacy


    expected_builder = schema["x-normalization"]["legacy_builder_decoration_normalization"]["remove_keys_by_kind"]
    actual_builder = next(ast.literal_eval(node.value) for node in py.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "LEGACY_BUILDER_DECORATION_KEYS" for t in node.targets))
    assert actual_builder == expected_builder
    rust_builder = rust_source.split("pub(crate) fn legacy_builder_decoration_keys", 1)[1].split("pub(crate) fn node_data_keys", 1)[0]
    assert dict(re.findall(r'"(\w+)" => "([^"]+)"', rust_builder)) == expected_builder
    manifest = json.loads((CONTRACT / "manifest.json").read_text())
    assert manifest["normalization"]["legacy_builder_decoration_normalization"] == schema["x-normalization"]["legacy_builder_decoration_normalization"]
