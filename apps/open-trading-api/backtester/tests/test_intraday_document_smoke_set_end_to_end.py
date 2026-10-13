from __future__ import annotations

import json
from pathlib import Path

from intraday_validation_test_support import assert_intraday_watch_bot_metadata


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"
SUMMARY_PATH = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/validation/reports/20260606T_doc_core_execute_r2/summary.json"
)

DOCUMENT_REQUIRED_SMOKE_SET = {
    "3m_bb_volume_breakout": "bb_volume_breakout_3m",
    "3m_opening_range_reclaim": "opening_range_reclaim_3m",
    "15m_ma20_stoch_pullback": "ma20_stoch_pullback_15m",
    "15m_orb_supercycle_trail": "orb_supercycle_trail_15m",
}


def _load_summary_runs(section_name: str) -> dict[str, dict[str, object]]:
    payload = json.loads(SUMMARY_PATH.read_text(encoding="utf-8"))
    runs = payload[section_name]["runs"]
    indexed: dict[str, dict[str, object]] = {}
    for run in runs:
        strategy_id = run.get("strategy_id") or run.get("preset_id") or run.get("id")
        if strategy_id:
            indexed[str(strategy_id)] = run
    return indexed


def test_document_required_smoke_bundle_is_wired_end_to_end() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    backtest_runs = _load_summary_runs("backtest")
    watchbot_runs = _load_summary_runs("watchbot")

    for alias, strategy_id in DOCUMENT_REQUIRED_SMOKE_SET.items():
        assert alias in document_text, f"document alias missing: {alias}"
        assert strategy_id in document_text, f"document concrete id missing: {strategy_id}"
        assert (TEMPLATES_DIR / f"{strategy_id}.kis.yaml").exists(), (
            f"template missing for document smoke strategy: {strategy_id}"
        )
        assert_intraday_watch_bot_metadata(strategy_id)
        assert strategy_id in backtest_runs, (
            f"executed summary backtest missing document smoke strategy: {strategy_id}"
        )
        assert backtest_runs[strategy_id].get("status") == "passed", (
            f"document smoke backtest not passed in executed summary: {strategy_id}"
        )
        assert strategy_id in watchbot_runs, (
            f"executed summary watch-bot missing document smoke strategy: {strategy_id}"
        )
        assert watchbot_runs[strategy_id].get("status") == "passed", (
            f"document smoke watch-bot not passed in executed summary: {strategy_id}"
        )
