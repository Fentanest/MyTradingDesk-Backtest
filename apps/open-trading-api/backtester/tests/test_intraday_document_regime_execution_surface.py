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
RSI_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/rsi_bull_regime_trail_15m.kis.yaml"
HIGHER_TF_RSI_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_rsi_bull_regime_atr_trail_15m.kis.yaml"
SUPERCYCLE_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/opening_range_supercycle_trail_15m.kis.yaml"
HIGHER_TF_SUPERCYCLE_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_opening_range_supercycle_trail_15m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_regime_execution_surface() -> None:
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
    supercycle_template_text = _read(SUPERCYCLE_TEMPLATE_PATH)
    higher_tf_supercycle_template_text = _read(HIGHER_TF_SUPERCYCLE_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "### A. `rsi_regime`" in doc_text
    assert "Builder catalog에서 `rsi_regime`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `rsi_bull_regime_*` preset family는" in doc_text
    assert "### B. `supercycle_regime`" in doc_text
    assert "Builder catalog에서 `supercycle_regime`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `*_supercycle_trail_*` preset family는" in doc_text
    assert "`backtester/templates/rsi_bull_regime_trail_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_rsi_bull_regime_atr_trail_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/opening_range_supercycle_trail_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_opening_range_supercycle_trail_15m.kis.yaml`" in doc_text
    assert "`test_intraday_document_regime_execution_surface.py`" in doc_text

    assert 'id: "rsi_regime"' in constants_text
    assert 'id: "supercycle_regime"' in constants_text
    assert '"rsi_regime": IndicatorInfo(' in indicator_registry_text
    assert '"supercycle_regime": IndicatorInfo(' in indicator_registry_text
    assert '"rsi_regime": {' in validator_text
    assert '"supercycle_regime": {' in validator_text
    assert 'indicator.id == "rsi_regime"' in generator_text
    assert 'elif ind.id == "rsi_regime":' in generator_text
    assert 'indicator.id == "supercycle_regime"' in generator_text
    assert 'elif ind.id == "supercycle_regime":' in generator_text

    assert "rsi_regime_bull" in indicators_text
    assert "rsi_regime_bear" in indicators_text
    assert "supercycle_regime_active" in indicators_text
    assert "supercycle_regime_score" in indicators_text
    assert '"rsi_regime_bull" => indicators::rsi_regime_bull(' in dsl_text
    assert '"rsi_regime_bear" => indicators::rsi_regime_bear(' in dsl_text
    assert '"supercycle_regime_active" => indicators::supercycle_regime_active(' in dsl_text
    assert '"supercycle_regime_score" => indicators::supercycle_regime_score(' in dsl_text
    assert '"rsi_regime" => {' in strategy_text
    assert '"supercycle_regime" => ResolvedIndicator::new(' in strategy_text

    assert "id: rsi_regime" in rsi_template_text
    assert "alias: rsi_regime_state" in rsi_template_text
    assert "id: rsi_regime" in higher_tf_rsi_template_text
    assert "alias: rsi_regime_state" in higher_tf_rsi_template_text
    assert "id: supercycle_regime" in supercycle_template_text
    assert "alias: supercycle" in supercycle_template_text
    assert "id: supercycle_regime" in higher_tf_supercycle_template_text
    assert "alias: supercycle" in higher_tf_supercycle_template_text

    assert '"strategy_id": "rsi_bull_regime_trail_15m"' in matrix_text
    assert '"strategy_id": "higher_tf_rsi_bull_regime_atr_trail_15m"' in matrix_text
    assert '"rsi_regime resolves"' in matrix_text
    assert '"strategy_id": "opening_range_supercycle_trail_15m"' in matrix_text
    assert '"strategy_id": "higher_tf_opening_range_supercycle_trail_15m"' in matrix_text
    assert '"supercycle_regime resolves"' in matrix_text
