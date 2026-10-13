from pathlib import Path

from intraday_validation_test_support import assert_intraday_watch_bot_metadata


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
RSI_EMA_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/rsi_ema_pullback_3m.kis.yaml"
VWAP_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/vwap_compression_breakout_15m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"
SUMMARY_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_mid_strategy_sections_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    rsi_ema_template_text = _read(RSI_EMA_TEMPLATE_PATH)
    vwap_template_text = _read(VWAP_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)
    summary_text = _read(SUMMARY_PATH)

    assert "## 7.2 3분봉 RSI + EMA 눌림목" in doc_text
    assert "- 대표 preset: `rsi_ema_pullback_3m`" in doc_text
    assert "`backtester/templates/rsi_ema_pullback_3m.kis.yaml`" in doc_text
    assert "## 7.5 15분봉 VWAP + 수렴 돌파" in doc_text
    assert "- 대표 preset: `vwap_compression_breakout_15m`" in doc_text
    assert "`backtester/templates/vwap_compression_breakout_15m.kis.yaml`" in doc_text
    assert "`strategy_builder/frontend/src/components/execute/StrategySelector.tsx`" in doc_text
    assert "`strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`" in doc_text
    assert "`test_intraday_document_mid_strategy_sections_execution_surface.py`" in doc_text

    assert "id: rsi_ema_pullback_3m" in rsi_ema_template_text
    assert "id: vwap_compression_breakout_15m" in vwap_template_text
    assert_intraday_watch_bot_metadata("rsi_ema_pullback_3m")
    assert_intraday_watch_bot_metadata("vwap_compression_breakout_15m")
    assert '"strategy_id": "rsi_ema_pullback_3m"' in matrix_text
    assert '"strategy_id": "vwap_compression_breakout_15m"' in matrix_text
    assert '"rsi_ema_pullback_3m"' in summary_text
    assert '"vwap_compression_breakout_15m"' in summary_text
