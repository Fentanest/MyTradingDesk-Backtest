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
RSI_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/rsi_bull_divergence_3m.kis.yaml"
HIGHER_TF_RSI_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_divergence_atr_trail_3m.kis.yaml"
STOCH_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/stoch_bull_divergence_3m.kis.yaml"
HIGHER_TF_STOCH_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_stoch_bull_divergence_atr_trail_3m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_secondary_divergence_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    constants_text = _read(CONSTANTS_PATH)
    indicator_registry_text = _read(INDICATOR_REGISTRY_PATH)
    validator_text = _read(VALIDATOR_PATH)
    generator_text = _read(GENERATOR_PATH)
    indicators_text = _read(INDICATORS_PATH)
    dsl_text = _read(DSL_PATH)
    strategy_text = _read(STRATEGY_PATH)
    rsi_template_text = _read(RSI_TEMPLATE_PATH)
    higher_tf_rsi_template_text = _read(HIGHER_TF_RSI_TEMPLATE_PATH)
    stoch_template_text = _read(STOCH_TEMPLATE_PATH)
    higher_tf_stoch_template_text = _read(HIGHER_TF_STOCH_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "### B. `rsi_divergence`" in doc_text
    assert "Builder catalog에서 `rsi_divergence`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `rsi_bull_divergence_*` preset family는" in doc_text
    assert "### C. `stochastic_divergence`" in doc_text
    assert "Builder catalog에서 `stochastic_divergence`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `stoch_bull_divergence_*` preset family는" in doc_text
    assert "`backtester/templates/rsi_bull_divergence_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_rsi_bull_divergence_atr_trail_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/stoch_bull_divergence_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_stoch_bull_divergence_atr_trail_3m.kis.yaml`" in doc_text
    assert "`test_intraday_document_secondary_divergence_execution_surface.py`" in doc_text

    assert 'id: "rsi_divergence"' in constants_text
    assert 'id: "stochastic_divergence"' in constants_text
    assert '"rsi_divergence": IndicatorInfo(' in indicator_registry_text
    assert '"stochastic_divergence": IndicatorInfo(' in indicator_registry_text
    assert '"rsi_divergence": {' in validator_text
    assert '"stochastic_divergence": {' in validator_text
    assert 'indicator.id == "rsi_divergence"' in generator_text
    assert 'elif ind.id == "rsi_divergence":' in generator_text
    assert 'indicator.id == "stochastic_divergence"' in generator_text
    assert 'elif ind.id == "stochastic_divergence":' in generator_text

    assert "pub fn rsi_divergence_bull(" in indicators_text
    assert "pub fn rsi_divergence_bear(" in indicators_text
    assert "pub fn stochastic_divergence_bull(" in indicators_text
    assert "pub fn stochastic_divergence_bear(" in indicators_text
    assert '"rsi_divergence_bull" => {' in dsl_text
    assert '"rsi_divergence_bear" => {' in dsl_text
    assert '"stochastic_divergence_bull" => indicators::stochastic_divergence_bull(' in dsl_text
    assert '"stochastic_divergence_bear" => indicators::stochastic_divergence_bear(' in dsl_text
    assert '"rsi_divergence" => ResolvedIndicator::new(' in strategy_text
    assert '"stochastic_divergence" => ResolvedIndicator::new(' in strategy_text
    assert '"rsi_divergence_bull" => Some(("rsi_divergence", "value"))' in strategy_text
    assert '"stochastic_divergence_bull" => Some(("stochastic_divergence", "value"))' in strategy_text

    assert "id: rsi_divergence" in rsi_template_text
    assert "alias: rsi_div" in rsi_template_text
    assert "id: rsi_divergence" in higher_tf_rsi_template_text
    assert "alias: rsi_div" in higher_tf_rsi_template_text
    assert "id: stochastic_divergence" in stoch_template_text
    assert "alias: stoch_div" in stoch_template_text
    assert "id: stochastic_divergence" in higher_tf_stoch_template_text
    assert "alias: stoch_div" in higher_tf_stoch_template_text

    assert '"strategy_id": "rsi_bull_divergence_3m"' in matrix_text
    assert '"strategy_id": "higher_tf_rsi_bull_divergence_atr_trail_3m"' in matrix_text
    assert '"rsi_divergence resolves"' in matrix_text
    assert '"strategy_id": "stoch_bull_divergence_3m"' in matrix_text
    assert '"strategy_id": "higher_tf_stoch_bull_divergence_atr_trail_3m"' in matrix_text
    assert '"stochastic_divergence resolves"' in matrix_text
