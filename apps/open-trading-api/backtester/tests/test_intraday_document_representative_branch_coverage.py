from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"

DOCUMENT_REPRESENTATIVE_BRANCH_REQUIREMENTS = {
    "bb_volume_breakout_3m": {
        "bb_volume_supercycle_trail_3m",
        "bb_volume_psar_supercycle_3m",
        "bb_volume_ema_trail_3m",
        "bb_volume_atr_trail_3m",
        "bb_volume_adaptive_exit_3m",
    },
    "rsi_ema_pullback_3m": {
        "rsi_ema_supercycle_trail_3m",
        "rsi_ema_psar_supercycle_3m",
        "rsi_ema_atr_trail_3m",
        "rsi_ema_adaptive_exit_3m",
    },
    "opening_range_reclaim_3m": {
        "opening_range_supercycle_reclaim_3m",
        "opening_range_psar_supercycle_reclaim_3m",
        "opening_range_ema_trail_3m",
        "opening_range_atr_trail_3m",
        "opening_range_adaptive_exit_3m",
    },
    "macd_bull_divergence_3m": {
        "macd_bull_divergence_supercycle_trail_3m",
        "macd_bull_divergence_psar_supercycle_3m",
        "macd_bull_divergence_ema_trail_3m",
        "macd_bull_divergence_atr_trail_3m",
        "macd_bull_divergence_adaptive_exit_3m",
    },
    "vwap_compression_breakout_15m": {
        "vwap_supercycle_trail_15m",
        "vwap_psar_supercycle_15m",
        "vwap_ema_trail_15m",
        "vwap_atr_trail_15m",
        "vwap_adaptive_exit_regime_15m",
    },
    "ma20_stoch_pullback_15m": {
        "ma20_stoch_supercycle_trail_15m",
        "ma20_stoch_psar_supercycle_15m",
        "ma20_stoch_ema_trail_15m",
        "ma20_stoch_atr_trail_15m",
        "ma20_stoch_adaptive_exit_15m",
    },
    "orb_supercycle_trail_15m": {
        "orb_psar_supercycle_15m",
        "orb_ema_trail_15m",
        "orb_ema_supercycle_trail_15m",
        "orb_ema_atr_trail_15m",
        "orb_adaptive_exit_regime_15m",
    },
}


def test_document_representative_strategies_keep_key_branch_variants() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for representative_id, required_branch_ids in sorted(
        DOCUMENT_REPRESENTATIVE_BRANCH_REQUIREMENTS.items()
    ):
        if representative_id not in document_text:
            failures.append(
                f"document missing representative preset id for branch coverage: {representative_id}"
            )
        representative_path = TEMPLATES_DIR / f"{representative_id}.kis.yaml"
        if not representative_path.exists():
            failures.append(f"missing representative template file: {representative_id}")

        for branch_id in sorted(required_branch_ids):
            if not (TEMPLATES_DIR / f"{branch_id}.kis.yaml").exists():
                failures.append(
                    f"{representative_id} -> missing required branch template: {branch_id}"
                )

    assert not failures, "\n".join(failures)
