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
TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/macd_bull_divergence_3m.kis.yaml"
HIGHER_TF_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_macd_bull_divergence_atr_trail_3m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_macd_divergence_execution_surface() -> None:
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

    assert "### A. `macd_divergence`" in doc_text
    assert "Builder catalog에서 `macd_divergence`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `macd_bull_divergence_*` preset family는" in doc_text
    assert "`strategy_builder/frontend/src/lib/builder/constants.ts`" in doc_text
    assert "`backtester/kis_backtest/core/indicator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/validator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/generator.py`" in doc_text
    assert "`core-engine-rust/src/indicators.rs`" in doc_text
    assert "`core-engine-rust/src/dsl.rs`" in doc_text
    assert "`core-engine-rust/src/strategy.rs`" in doc_text
    assert "`backtester/templates/macd_bull_divergence_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_macd_bull_divergence_atr_trail_3m.kis.yaml`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`test_intraday_document_macd_divergence_execution_surface.py`" in doc_text

    assert 'id: "macd_divergence"' in constants_text
    assert '"macd_divergence"' in indicator_registry_text
    assert '"macd_divergence": {' in validator_text
    assert 'macd_divergence' in generator_text
    assert 'indicator.id == "macd_divergence"' in generator_text
    assert 'elif ind.id == "macd_divergence":' in generator_text

    assert "pub fn macd_divergence_bull(" in indicators_text
    assert "pub fn macd_divergence_bear(" in indicators_text
    assert '"macd_divergence_bull" => indicators::macd_divergence_bull(' in dsl_text
    assert '"macd_divergence_bear" => indicators::macd_divergence_bear(' in dsl_text
    assert '"macd_divergence" => ResolvedIndicator::new(' in strategy_text
    assert '"macd_divergence_bull" => Some(("macd_divergence", "value"))' in strategy_text
    assert '"macd_divergence_bear" => Some(("macd_divergence", "bear"))' in strategy_text

    assert "id: macd_divergence" in template_text
    assert "alias: macd_div" in template_text
    assert "id: macd_bull_divergence_3m" in template_text
    assert "id: macd_divergence" in higher_tf_template_text
    assert "alias: macd_div" in higher_tf_template_text
    assert "id: higher_tf_macd_bull_divergence_atr_trail_3m" in higher_tf_template_text

    assert '"strategy_id": "macd_bull_divergence_3m"' in matrix_text
    assert '"strategy_id": "higher_tf_macd_bull_divergence_atr_trail_3m"' in matrix_text
    assert '"macd_divergence resolves"' in matrix_text
