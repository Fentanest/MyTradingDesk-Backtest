from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
CONSTANTS_PATH = REPO_ROOT / "apps/open-trading-api/strategy_builder/frontend/src/lib/builder/constants.ts"
INDICATOR_REGISTRY_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/core/indicator.py"
VALIDATOR_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/codegen/validator.py"
GENERATOR_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/codegen/generator.py"
INDICATORS_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/indicators.rs"
DSL_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/dsl.rs"
STRATEGY_PATH = REPO_ROOT / "apps/open-trading-api/core-engine-rust/src/indicator_map.rs"
TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/opening_range_reclaim_3m.kis.yaml"
HIGHER_TF_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_opening_range_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    constants_text = _read(CONSTANTS_PATH)
    indicator_registry_text = _read(INDICATOR_REGISTRY_PATH)
    validator_text = _read(VALIDATOR_PATH)
    generator_text = _read(GENERATOR_PATH)
    indicators_text = _read(INDICATORS_PATH)
    dsl_text = _read(DSL_PATH)
    strategy_text = _read(STRATEGY_PATH)
    template_text = _read(TEMPLATE_PATH)
    higher_tf_template_text = _read(HIGHER_TF_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "### A. `opening_range`" in doc_text
    assert "Builder catalog에서 `opening_range`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `opening_range_reclaim_*`" in doc_text
    assert "`strategy_builder/frontend/src/lib/builder/constants.ts`" in doc_text
    assert "`backtester/kis_backtest/core/indicator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/validator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/generator.py`" in doc_text
    assert "`core-engine-rust/src/indicators.rs`" in doc_text
    assert "`core-engine-rust/src/dsl.rs`" in doc_text
    assert "`core-engine-rust/src/strategy.rs`" in doc_text
    assert "`backtester/templates/opening_range_reclaim_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`test_intraday_document_opening_range_execution_surface.py`" in doc_text

    assert 'id: "opening_range"' in constants_text
    assert 'nameKo: "시초 범위"' in constants_text
    assert '"opening_range": IndicatorInfo(' in indicator_registry_text
    assert '"opening_range": {' in validator_text
    assert '"opening_range",' in generator_text
    assert 'indicator.id == "opening_range"' in generator_text
    assert 'elif ind.id == "opening_range":' in generator_text

    assert "pub fn opening_range_high(" in indicators_text
    assert "pub fn opening_range_low(" in indicators_text
    assert "pub fn opening_range_mid(" in indicators_text
    assert "pub fn opening_range_range_pct(" in indicators_text
    assert '"opening_range_high" => indicators::opening_range_high(candles, p(0).max(1)),' in dsl_text
    assert '"opening_range_low" => indicators::opening_range_low(candles, p(0).max(1)),' in dsl_text
    assert '"opening_range_mid" => indicators::opening_range_mid(candles, p(0).max(1)),' in dsl_text
    assert '"opening_range_range_pct" => {' in dsl_text
    assert '"opening_range" => {' in strategy_text
    assert '"opening_range_high" => Some(("opening_range", "value"))' in strategy_text
    assert '"opening_range_mid" => Some(("opening_range", "mid"))' in strategy_text

    assert "id: opening_range" in template_text
    assert "alias: opening_band" in template_text
    assert "id: opening_range" in higher_tf_template_text
    assert "alias: opening_band" in higher_tf_template_text

    assert '"strategy_id": "opening_range_reclaim_3m"' in matrix_text
    assert '"strategy_id": "higher_tf_orb_atr_trail_reclaim_3m"' in matrix_text
    assert '"opening_range resolves"' in matrix_text
