from pathlib import Path

from intraday_validation_test_support import assert_intraday_watch_bot_metadata


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = REPO_ROOT / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
TEMPLATE_PATH = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental/opening_range_reclaim_3m.kis.yaml"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"
SUMMARY_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_opening_range_strategy_section_execution_surface() -> None:
    doc_text = _read(DOC_PATH)
    template_text = _read(TEMPLATE_PATH)
    matrix_text = _read(MATRIX_PATH)
    summary_text = _read(SUMMARY_PATH)

    assert "## 7.3 3분봉 장초 ORB + 정배열 전환" in doc_text
    assert "- 대표 preset: `opening_range_reclaim_3m`" in doc_text
    assert "`backtester/templates/opening_range_reclaim_3m.kis.yaml`" in doc_text
    assert "`strategy_builder/frontend/src/components/execute/StrategySelector.tsx`" in doc_text
    assert "`strategy_builder/frontend/src/components/watch-bot/WatchBotJobForm.tsx`" in doc_text
    assert "`backtester/validation/intraday_preset_matrix.json`" in doc_text
    assert "`backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json`" in doc_text
    assert "`test_intraday_document_opening_range_strategy_section_execution_surface.py`" in doc_text

    assert "id: opening_range_reclaim_3m" in template_text
    assert_intraday_watch_bot_metadata("opening_range_reclaim_3m")
    assert '"strategy_id": "opening_range_reclaim_3m"' in matrix_text
    assert '"opening_range_reclaim_3m"' in summary_text
