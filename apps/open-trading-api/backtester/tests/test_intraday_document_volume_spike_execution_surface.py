from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
INDICATOR_REGISTRY_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/core/indicator.py"
VALIDATOR_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/codegen/validator.py"
GENERATOR_PATH = REPO_ROOT / "apps/open-trading-api/backtester/kis_backtest/codegen/generator.py"
TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/volume_spike_reclaim_3m.kis.yaml"
HIGHER_TF_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/higher_tf_volume_spike_reclaim_3m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_volume_spike_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    indicator_registry_text = _read(INDICATOR_REGISTRY_PATH)
    validator_text = _read(VALIDATOR_PATH)
    generator_text = _read(GENERATOR_PATH)
    template_text = _read(TEMPLATE_PATH)
    higher_tf_template_text = _read(HIGHER_TF_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)

    assert "Lean validator/codegen 경로와 실제 `volume_spike_*` preset family에서도" in doc_text
    assert "`backtester/kis_backtest/core/indicator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/validator.py`" in doc_text
    assert "`backtester/kis_backtest/codegen/generator.py`" in doc_text
    assert "`backtester/templates/volume_spike_reclaim_3m.kis.yaml`" in doc_text
    assert "`backtester/templates/higher_tf_volume_spike_reclaim_3m.kis.yaml`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`test_intraday_document_volume_spike_execution_surface.py`" in doc_text

    assert 'id="volume_spike"' in indicator_registry_text
    assert '"volume_spike": {' in validator_text
    assert 'indicator_id == "volume_spike"' in validator_text
    assert '"volume_spike",' in generator_text
    assert 'if indicator.id == "volume_spike":' in generator_text
    assert 'elif ind.id == "volume_spike":' in generator_text

    assert "id: volume_spike" in template_text
    assert "alias: volume_spike_gate" in template_text
    assert "id: volume_spike" in higher_tf_template_text
    assert "alias: volume_spike_gate" in higher_tf_template_text

    assert '"strategy_id": "volume_spike_reclaim_3m"' in matrix_text
    assert '"strategy_id": "higher_tf_volume_spike_reclaim_3m"' in matrix_text
    assert '"volume_spike resolves"' in matrix_text
    assert '"volume_spike gate compiles in runtime"' in matrix_text
