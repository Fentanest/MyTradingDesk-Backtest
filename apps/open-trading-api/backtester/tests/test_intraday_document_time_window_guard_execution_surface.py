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
VWAP_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/vwap_compression_breakout_15m.kis.yaml"
ORB_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/orb_supercycle_trail_15m.kis.yaml"
HIGHER_TF_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml"
WATCHBOT_EXEC_TEST_PATH = REPO_ROOT / "apps/open-trading-api/backtester/tests/test_intraday_document_watchbot_execution_coverage.py"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"



def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")






def test_document_time_window_guard_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    constants_text = _read(CONSTANTS_PATH)
    indicator_registry_text = _read(INDICATOR_REGISTRY_PATH)
    validator_text = _read(VALIDATOR_PATH)
    generator_text = _read(GENERATOR_PATH)
    indicators_text = _read(INDICATORS_PATH)
    dsl_text = _read(DSL_PATH)
    strategy_text = _read(STRATEGY_PATH)
    vwap_template_text = _read(VWAP_TEMPLATE_PATH)
    orb_template_text = _read(ORB_TEMPLATE_PATH)
    higher_tf_template_text = _read(HIGHER_TF_TEMPLATE_PATH)
    watchbot_exec_test_text = _read(WATCHBOT_EXEC_TEST_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "### B. `time_window_guard`" in doc_text
    assert "Builder catalog에서 `time_window_guard`를 단일 primitive로 노출하고" in doc_text
    assert "watch-bot 모델과 실행 루프도 같은 시간 규칙 필드를 공유하며" in doc_text
    assert "`strategy_builder/frontend/src/lib/builder/constants.ts`" in doc_text
    assert "`backtester/kis_backtest/core/indicator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/validator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/generator.py`" in doc_text
    assert "`core-engine-rust/src/indicators.rs`" in doc_text
    assert "`core-engine-rust/src/dsl.rs`" in doc_text
    assert "`core-engine-rust/src/strategy.rs`" in doc_text
    assert "`core-engine-rust/src/watch_bot/model.rs`" in doc_text
    assert "`core-engine-rust/src/watch_bot/evaluation.rs`" in doc_text
    assert "`backtester/templates/vwap_compression_breakout_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/orb_supercycle_trail_15m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_orb_atr_trail_reclaim_3m.kis.yaml`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`test_intraday_document_watchbot_execution_coverage.py`" in doc_text
    assert "`test_intraday_document_time_window_guard_execution_surface.py`" in doc_text

    assert 'id: "time_window_guard"' in constants_text
    assert 'nameKo: "시간 규칙 가드"' in constants_text
    assert '"time_window_guard": IndicatorInfo(' in indicator_registry_text
    assert '"time_window_guard": {' in validator_text
    assert '"time_window_guard",' in generator_text
    assert 'indicator.id == "time_window_guard"' in generator_text
    assert 'elif ind.id == "time_window_guard":' in generator_text

    assert "pub fn time_window_guard_allow_entry(" in indicators_text
    assert "pub fn time_window_guard_force_exit(" in indicators_text
    assert "pub fn time_window_guard_overnight_allowed(" in indicators_text
    assert '"time_window_guard_allow_entry" => indicators::time_window_guard_allow_entry(' in dsl_text
    assert '"time_window_guard_force_exit" => indicators::time_window_guard_force_exit(' in dsl_text
    assert '"time_window_guard_overnight_allowed" => {' in dsl_text
    assert '"time_window_guard" => {' in strategy_text
    assert '"time_window_guard_allow_entry" => Some(("time_window_guard", "value"))' in strategy_text
    assert '"time_window_guard_force_exit" => Some(("time_window_guard", "force_exit"))' in strategy_text

    assert "id: time_window_guard" in vwap_template_text
    assert "alias: session_gate" in vwap_template_text
    assert "id: time_window_guard" in orb_template_text
    assert "alias: session_gate" in orb_template_text
    assert "id: time_window_guard" in higher_tf_template_text
    assert "alias: session_gate" in higher_tf_template_text

    assert '"time_window_and_force_exit"' in watchbot_exec_test_text
    assert '"time_window_guard mirrors watchbot time window"' in watchbot_exec_test_text
    assert '"force_exit_at_hhmm applies when overnight is disabled"' in watchbot_exec_test_text

    assert '"strategy_id": "vwap_compression_breakout_15m"' in matrix_text
    assert '"strategy_id": "orb_supercycle_trail_15m"' in matrix_text
    assert '"time_window_guard mirrors watchbot time window"' in matrix_text
    assert '"force_exit_at_hhmm applies when overnight is disabled"' in matrix_text
