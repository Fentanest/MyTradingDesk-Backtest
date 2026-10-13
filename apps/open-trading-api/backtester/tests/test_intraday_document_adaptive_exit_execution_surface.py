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
HIGHER_TF_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_adaptive_exit_regime_15m.kis.yaml"
VWAP_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/vwap_adaptive_exit_regime_15m.kis.yaml"
WATCHBOT_EXEC_TEST_PATH = REPO_ROOT / "apps/open-trading-api/backtester/tests/test_intraday_document_watchbot_execution_coverage.py"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_adaptive_exit_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    constants_text = _read(CONSTANTS_PATH)
    indicator_registry_text = _read(INDICATOR_REGISTRY_PATH)
    validator_text = _read(VALIDATOR_PATH)
    generator_text = _read(GENERATOR_PATH)
    indicators_text = _read(INDICATORS_PATH)
    dsl_text = _read(DSL_PATH)
    strategy_text = _read(STRATEGY_PATH)
    higher_tf_template_text = _read(HIGHER_TF_TEMPLATE_PATH)
    vwap_template_text = _read(VWAP_TEMPLATE_PATH)
    watchbot_exec_test_text = _read(WATCHBOT_EXEC_TEST_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "### C. `adaptive_exit`" in doc_text
    assert "Builder catalog에서 `adaptive_exit`를 단일 primitive로 노출하고" in doc_text
    assert "Lean validator/codegen과 실제 `adaptive_exit_regime_*` 및 `vwap_adaptive_exit_regime_*` preset family는" in doc_text
    assert "adaptive trail activation 이후 일반 take-profit 억제" in doc_text
    assert "`backtester/templates/higher_tf_adaptive_exit_regime_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/vwap_adaptive_exit_regime_15m.kis.yaml`" in doc_text
    assert "`test_intraday_document_watchbot_execution_coverage.py`" in doc_text
    assert "`test_intraday_document_adaptive_exit_execution_surface.py`" in doc_text

    assert 'id: "adaptive_exit"' in constants_text
    assert '"adaptive_exit": IndicatorInfo(' in indicator_registry_text
    assert '"adaptive_exit": {' in validator_text
    assert 'indicator.id == "adaptive_exit"' in generator_text
    assert 'elif ind.id == "adaptive_exit":' in generator_text

    assert "pub fn adaptive_exit_trail_level(" in indicators_text
    assert "pub fn adaptive_exit_inhibit_exit(" in indicators_text
    assert "pub fn adaptive_exit_allow_exit(" in indicators_text
    assert "pub fn adaptive_exit_overheat_exit(" in indicators_text
    assert "pub fn adaptive_exit_bull_mode(" in indicators_text
    assert "pub fn adaptive_exit_trail_pct(" in indicators_text
    assert '"adaptive_exit_trail_level" => indicators::adaptive_exit_trail_level(' in dsl_text
    assert '"adaptive_exit_inhibit_exit" => indicators::adaptive_exit_inhibit_exit(' in dsl_text
    assert '"adaptive_exit_allow_exit" => indicators::adaptive_exit_allow_exit(' in dsl_text
    assert '"adaptive_exit_overheat_exit" => indicators::adaptive_exit_overheat_exit(' in dsl_text
    assert '"adaptive_exit_bull_mode" => indicators::adaptive_exit_bull_mode(' in dsl_text
    assert '"adaptive_exit_trail_pct" => indicators::adaptive_exit_trail_pct(' in dsl_text
    assert '"adaptive_exit" => {' in strategy_text
    assert '"adaptive_exit_trail_level" => Some(("adaptive_exit", "value"))' in strategy_text
    assert '"adaptive_exit_inhibit_exit" => Some(("adaptive_exit", "inhibit_exit"))' in strategy_text

    assert "id: adaptive_exit" in higher_tf_template_text
    assert "alias: adaptive_guard" in higher_tf_template_text
    assert "id: higher_tf_adaptive_exit_regime_15m" in higher_tf_template_text
    assert "id: adaptive_exit" in vwap_template_text
    assert "alias: adaptive_guard" in vwap_template_text
    assert "id: vwap_adaptive_exit_regime_15m" in vwap_template_text

    assert '"adaptive_trail_inhibits_plain_take_profit"' in watchbot_exec_test_text
    assert '"adaptive_exit_regime_15m"' in watchbot_exec_test_text
    assert '"higher_tf_adaptive_exit_regime_15m"' in watchbot_exec_test_text
    assert '"plain take-profit remains inhibited after adaptive trail activation"' in watchbot_exec_test_text

    assert '"strategy_id": "adaptive_exit_regime_15m"' in matrix_text
    assert '"strategy_id": "higher_tf_adaptive_exit_regime_15m"' in matrix_text
    assert '"strategy_id": "vwap_adaptive_exit_regime_15m"' in matrix_text
    assert '"adaptive_exit resolves"' in matrix_text
    assert '"plain take-profit remains inhibited after adaptive trail activation"' in matrix_text
