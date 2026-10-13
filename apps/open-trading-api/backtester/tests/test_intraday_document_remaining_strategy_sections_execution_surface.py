from pathlib import Path

from intraday_validation_test_support import assert_intraday_watch_bot_metadata


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
MA20_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/ma20_stoch_pullback_15m.kis.yaml"
ORB_TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/orb_supercycle_trail_15m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"
SUMMARY_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_remaining_strategy_sections_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    ma20_template_text = _read(MA20_TEMPLATE_PATH)
    orb_template_text = _read(ORB_TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)
    summary_text = _read(SUMMARY_PATH)

    assert "## 7.6 15분봉 20이평 지지 + 스토캐스틱 슬로우" in doc_text
    assert "- 대표 preset: `ma20_stoch_pullback_15m`" in doc_text
    assert "`backtester/templates/ma20_stoch_pullback_15m.kis.yaml`" in doc_text
    assert "## 7.7 15분봉 ORB + 슈퍼사이클 trailing" in doc_text
    assert "- 대표 preset: `orb_supercycle_trail_15m`" in doc_text
    assert "`backtester/templates/orb_supercycle_trail_15m.kis.yaml`" in doc_text
    assert "`strategy_builder/frontend/src/components/execute/StrategySelector.tsx`" in doc_text
    assert "`strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`" in doc_text
    assert "`test_intraday_document_remaining_strategy_sections_execution_surface.py`" in doc_text

    assert "id: ma20_stoch_pullback_15m" in ma20_template_text
    assert "id: orb_supercycle_trail_15m" in orb_template_text
    assert_intraday_watch_bot_metadata("ma20_stoch_pullback_15m")
    assert_intraday_watch_bot_metadata("orb_supercycle_trail_15m")
    assert '"strategy_id": "ma20_stoch_pullback_15m"' in matrix_text
    assert '"strategy_id": "orb_supercycle_trail_15m"' in matrix_text
    assert '"ma20_stoch_pullback_15m"' in summary_text
    assert '"orb_supercycle_trail_15m"' in summary_text
