from __future__ import annotations

import json
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"
MATRIX_PATH = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"
)

DOCUMENT_REPRESENTATIVE_HIGHER_TF_SURFACE_PRESETS = {
    "higher_tf_bb_volume_breakout_3m",
    "higher_tf_rsi_ema_pullback_3m",
    "higher_tf_orb_reclaim_3m",
    "higher_tf_macd_bull_divergence_3m",
    "higher_tf_vwap_compression_breakout_15m",
    "higher_tf_ma20_stoch_pullback_15m",
    "higher_tf_orb_supercycle_trail_15m",
}


def test_document_representative_higher_tf_presets_keep_offline_validation_evidence() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    backtest_ids = {entry["strategy_id"] for entry in matrix["backtest_smoke_cases"]}
    watchbot_ids = {entry["strategy_id"] for entry in matrix["watchbot_invariant_cases"]}

    failures: list[str] = []

    for preset_id in sorted(DOCUMENT_REPRESENTATIVE_HIGHER_TF_SURFACE_PRESETS):
        if preset_id not in document_text:
            failures.append(f"document missing higher_tf anchor preset id: {preset_id}")
        if not (TEMPLATES_DIR / f"{preset_id}.kis.yaml").exists():
            failures.append(f"missing higher_tf representative template file: {preset_id}")
        if preset_id not in backtest_ids:
            failures.append(f"missing backtest matrix case for higher_tf preset: {preset_id}")
        if preset_id not in watchbot_ids:
            failures.append(f"missing watch-bot invariant case for higher_tf preset: {preset_id}")

    assert not failures, "\n".join(failures)
