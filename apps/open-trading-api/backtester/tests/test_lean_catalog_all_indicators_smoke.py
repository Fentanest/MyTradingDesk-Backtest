"""§8.2 #1 smoke: every UI indicator/candlestick default generates valid LEAN Python."""
from __future__ import annotations

import json
from pathlib import Path

import pytest
import yaml
from lean_catalog_support import ui_candlesticks, ui_indicator_params, ui_indicators
from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
from kis_backtest.core.candlestick import CANDLESTICK_REGISTRY
from kis_backtest.core.indicator import INDICATOR_REGISTRY
from kis_backtest.file.loader import StrategyFileLoader

ROOT = Path(__file__).resolve().parents[4]
MANIFEST = json.loads((ROOT / "contracts/strategy/manifest.json").read_text(encoding="utf-8"))


def _generate(document: dict, *, interval: str = "1d") -> str:
    schema = StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document), {})
    config = CodeGenConfig(
        market="krx",
        interval=interval,
        currency="KRW",
        symbol_markets={"005930": "KOSPI"},
    )
    return LeanCodeGenerator(schema, config).generate(["005930"], "2026-01-01", "2026-03-31")


def _indicator_document(indicator_id: str, params: dict, output: str, *, output_override: str | None = None) -> dict:
    resolved_output = output_override or output
    return {
        "version": "1.2",
        "metadata": {"name": f"smoke {indicator_id}"},
        "strategy": {
            "id": f"smoke_{indicator_id}",
            "indicators": [
                {
                    "id": indicator_id,
                    "alias": "ind_1",
                    "output": resolved_output,
                    "params": params,
                }
            ],
            "entry": {
                "logic": "AND",
                "conditions": [
                    {
                        "indicator": "ind_1",
                        "indicator_output": resolved_output,
                        "operator": "greater_than",
                        "value": -1e12,
                    }
                ],
            },
            "exit": {
                "logic": "OR",
                "conditions": [
                    {
                        "indicator": "ind_1",
                        "indicator_output": resolved_output,
                        "operator": "less_than",
                        "value": 1e12,
                    }
                ],
            },
        },
    }


def _assert_compiles(code: str, label: str) -> None:
    compile(code, f"<lean:{label}>", "exec")


def test_catalog_matches_manifest_and_python_registries():
    indicators = ui_indicators()
    candlesticks = ui_candlesticks()

    assert len(indicators) == 112
    assert len(candlesticks) == 66
    indicator_ids = [item["id"] for item in indicators]
    candlestick_ids = [item["id"] for item in candlesticks]
    assert len(set(indicator_ids)) == len(indicator_ids)
    assert len(set(candlestick_ids)) == len(candlestick_ids)

    manifest_outputs = {item["id"]: item["outputs"] for item in MANIFEST["ui_indicator_outputs"]}
    parsed_outputs = {item["id"]: [output["id"] for output in item["outputs"]] for item in indicators}
    assert manifest_outputs == parsed_outputs
    assert len(manifest_outputs) == 112

    catalog_ids = {item["id"] for item in MANIFEST["indicator_catalog"]}
    assert catalog_ids <= set(indicator_ids)
    assert set(INDICATOR_REGISTRY) == set(indicator_ids)

    manifest_candles = [item["id"] for item in MANIFEST["candlestick_catalog"]]
    assert set(manifest_candles) == set(candlestick_ids)
    assert set(CANDLESTICK_REGISTRY) == set(candlestick_ids)
    assert MANIFEST["catalog_counts"]["ui_indicators"] == 112
    assert MANIFEST["catalog_counts"]["ui_patterns"] == 66
    assert MANIFEST["catalog_counts"]["candlestick_registry"] == 66


@pytest.mark.parametrize(
    "definition",
    ui_indicators(),
    ids=lambda item: item["id"],
)
def test_every_ui_indicator_default_generates_and_compiles(definition):
    indicator_id = definition["id"]
    params = ui_indicator_params(definition)
    output = definition["defaultOutput"]
    code = _generate(_indicator_document(indicator_id, params, output))
    _assert_compiles(code, indicator_id)


@pytest.mark.parametrize(
    "indicator_id,params,output",
    [
        ("maximum", {"period": 20, "source": "close"}, "value"),
        ("maximum", {"period": 20, "source": "high"}, "value"),
        ("minimum", {"period": 20, "source": "close"}, "value"),
        ("minimum", {"period": 20, "source": "low"}, "value"),
        ("ma_gap_pct", {"fast_period": 60, "slow_period": 120, "lookback_bars": 5}, "gap_pct"),
        ("ma_gap_pct", {"fast_period": 60, "slow_period": 120, "lookback_bars": 5}, "change_pct"),
        ("price_source", {}, "close"),
        ("price_source", {}, "open"),
        ("price_source", {}, "high"),
        ("price_source", {}, "low"),
        ("price_source", {}, "volume"),
        ("price_source", {}, "change"),
        ("high_breakout_level", {"lookback_bars": 20, "offset_bars": 1, "breakout_pct": 1.0}, "value"),
        ("foreign_net_buy", {"period": 1}, "value"),
        ("foreign_net_buy", {"period": 1}, "qty"),
        ("foreign_net_buy", {"period": 1}, "consecutive_days"),
        ("inst_net_buy", {"period": 1}, "value"),
        ("inst_net_buy", {"period": 1}, "qty"),
        ("inst_net_buy", {"period": 1}, "consecutive_days"),
        ("retail_net_buy", {"period": 1}, "value"),
        ("retail_net_buy", {"period": 1}, "qty"),
        ("retail_net_buy", {"period": 1}, "consecutive_days"),
    ],
)
def test_catalog_extra_output_and_source_variants_generate_and_compile(indicator_id, params, output):
    code = _generate(_indicator_document(indicator_id, params, output))
    _assert_compiles(code, f"{indicator_id}:{output}")


@pytest.mark.parametrize(
    "pattern",
    ui_candlesticks(),
    ids=lambda item: item["id"],
)
def test_every_ui_candlestick_default_generates_and_compiles(pattern):
    pattern_id = pattern["id"]
    document = {
        "version": "1.2",
        "metadata": {"name": f"smoke {pattern_id}"},
        "strategy": {
            "id": f"smoke_cs_{pattern_id}",
            "indicators": [],
            "candlesticks": [{"id": pattern_id, "alias": "cs_1"}],
            "entry": {
                "logic": "AND",
                "conditions": [{"candlestick": "cs_1", "signal": "detected"}],
            },
            "exit": {
                "logic": "OR",
                "conditions": [{"candlestick": "cs_1", "signal": "detected"}],
            },
        },
    }
    code = _generate(document)
    _assert_compiles(code, pattern_id)
