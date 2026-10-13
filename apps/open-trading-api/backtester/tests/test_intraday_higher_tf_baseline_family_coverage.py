from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"

FAMILY_HIGHER_TF_BASELINE_CASES = {
    "bb_volume_breakout_3m": {
        "anchor": "higher_tf_bb_volume_breakout_3m",
        "derived_higher_tf": [
            "higher_tf_bb_volume_supercycle_trail_3m",
            "higher_tf_bb_volume_atr_trail_3m",
            "higher_tf_bb_volume_adaptive_exit_3m",
        ],
    },
    "rsi_ema_pullback_3m": {
        "anchor": "higher_tf_rsi_ema_pullback_3m",
        "derived_higher_tf": [
            "higher_tf_rsi_ema_supercycle_trail_3m",
            "higher_tf_rsi_ema_atr_trail_3m",
            "higher_tf_rsi_ema_adaptive_exit_3m",
        ],
    },
    "opening_range_reclaim_3m": {
        "anchor": "higher_tf_orb_reclaim_3m",
        "derived_higher_tf": [
            "higher_tf_orb_supercycle_reclaim_3m",
            "higher_tf_orb_atr_trail_reclaim_3m",
            "higher_tf_orb_adaptive_reclaim_3m",
        ],
    },
    "macd_bull_divergence_3m": {
        "anchor": "higher_tf_macd_bull_divergence_3m",
        "derived_higher_tf": [
            "higher_tf_macd_bull_divergence_supercycle_trail_3m",
            "higher_tf_macd_bull_divergence_atr_trail_3m",
            "higher_tf_macd_bull_divergence_adaptive_exit_3m",
        ],
    },
    "vwap_compression_breakout_15m": {
        "anchor": "higher_tf_vwap_compression_breakout_15m",
        "derived_higher_tf": [
            "higher_tf_vwap_supercycle_trail_15m",
            "higher_tf_vwap_atr_trail_15m",
            "higher_tf_vwap_adaptive_exit_regime_15m",
        ],
    },
    "ma20_stoch_pullback_15m": {
        "anchor": "higher_tf_ma20_stoch_pullback_15m",
        "derived_higher_tf": [
            "higher_tf_ma20_stoch_supercycle_trail_15m",
            "higher_tf_ma20_stoch_atr_trail_15m",
            "higher_tf_ma20_stoch_adaptive_exit_15m",
        ],
    },
    "rsi_bull_regime_trail_15m": {
        "anchor": "higher_tf_rsi_bull_regime_trail_15m",
        "derived_higher_tf": [
            "higher_tf_rsi_bull_supercycle_trail_15m",
            "higher_tf_rsi_bull_regime_atr_trail_15m",
            "higher_tf_rsi_bull_regime_adaptive_exit_15m",
        ],
    },
}


def test_intraday_family_with_higher_tf_variants_keeps_baseline_higher_tf_anchor() -> None:
    template_ids = {
        path.name.removesuffix(".kis.yaml")
        for path in TEMPLATES_DIR.glob("*.kis.yaml")
    }
    missing: list[str] = []

    for root_id, meta in sorted(FAMILY_HIGHER_TF_BASELINE_CASES.items()):
        anchor = meta["anchor"]
        derived_higher_tf = [tid for tid in meta["derived_higher_tf"] if tid in template_ids]

        if root_id not in template_ids:
            missing.append(f"missing family root template {root_id}")
            continue
        if not derived_higher_tf:
            missing.append(f"{root_id} -> no derived higher_tf variants found to justify anchor coverage")
            continue
        if anchor not in template_ids:
            missing.append(
                f"{root_id} -> missing baseline higher_tf anchor {anchor} while derived variants exist: {', '.join(derived_higher_tf)}"
            )

    assert not missing, "\n".join(missing)
