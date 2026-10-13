from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"

VARIANT_ALIAS_ROOT_CASES = {
    "adaptive_supercycle_trail_15m": "adaptive_exit_regime_15m",
    "adaptive_psar_supercycle_15m": "adaptive_exit_regime_15m",
    "higher_tf_adaptive_supercycle_trail_15m": "higher_tf_adaptive_exit_regime_15m",
    "higher_tf_adaptive_psar_supercycle_15m": "higher_tf_adaptive_exit_regime_15m",
    "bb_volume_supercycle_trail_3m": "bb_volume_breakout_3m",
    "bb_volume_psar_supercycle_3m": "bb_volume_breakout_3m",
    "higher_tf_bb_volume_supercycle_trail_3m": "higher_tf_bb_volume_breakout_3m",
    "higher_tf_bb_volume_psar_supercycle_3m": "higher_tf_bb_volume_breakout_3m",
    "contracting_supercycle_trail_3m": "contracting_breakout_3m",
    "contracting_psar_supercycle_3m": "contracting_breakout_3m",
    "higher_tf_contracting_supercycle_trail_3m": "higher_tf_contracting_breakout_3m",
    "higher_tf_contracting_psar_supercycle_3m": "higher_tf_contracting_breakout_3m",
    "contracting_range_supercycle_trail_15m": "contracting_range_breakout_15m",
    "contracting_range_psar_supercycle_15m": "contracting_range_breakout_15m",
    "higher_tf_contracting_range_supercycle_trail_15m": "higher_tf_contracting_range_breakout_15m",
    "higher_tf_contracting_range_psar_supercycle_15m": "higher_tf_contracting_range_breakout_15m",
    "ma20_stoch_supercycle_trail_15m": "ma20_stoch_pullback_15m",
    "ma20_stoch_psar_supercycle_15m": "ma20_stoch_pullback_15m",
    "higher_tf_ma20_stoch_supercycle_trail_15m": "higher_tf_ma20_stoch_pullback_15m",
    "higher_tf_ma20_stoch_psar_supercycle_15m": "higher_tf_ma20_stoch_pullback_15m",
    "macd_bull_divergence_supercycle_trail_3m": "macd_bull_divergence_3m",
    "macd_bull_divergence_psar_supercycle_3m": "macd_bull_divergence_3m",
    "higher_tf_macd_bull_divergence_supercycle_trail_3m": "higher_tf_macd_bull_divergence_3m",
    "higher_tf_macd_bull_divergence_psar_supercycle_3m": "higher_tf_macd_bull_divergence_3m",
    "opening_range_supercycle_trail_15m": "opening_range_breakout_15m",
    "opening_range_psar_supercycle_15m": "opening_range_breakout_15m",
    "higher_tf_opening_range_supercycle_trail_15m": "higher_tf_opening_range_breakout_15m",
    "higher_tf_opening_range_psar_supercycle_15m": "higher_tf_opening_range_breakout_15m",
    "opening_range_supercycle_reclaim_3m": "opening_range_reclaim_3m",
    "opening_range_psar_supercycle_reclaim_3m": "opening_range_reclaim_3m",
    "opening_range_atr_supercycle_reclaim_3m": "opening_range_atr_trail_3m",
    "opening_range_atr_psar_supercycle_reclaim_3m": "opening_range_atr_trail_3m",
    "opening_range_ema_supercycle_reclaim_3m": "opening_range_ema_trail_3m",
    "opening_range_ema_psar_supercycle_reclaim_3m": "opening_range_ema_trail_3m",
    "orb_supercycle_trail_15m": "opening_range_breakout_15m",
    "orb_psar_supercycle_15m": "opening_range_breakout_15m",
    "higher_tf_orb_supercycle_trail_15m": "higher_tf_opening_range_breakout_15m",
    "higher_tf_orb_psar_supercycle_15m": "higher_tf_opening_range_breakout_15m",
    "orb_ema_stack_supercycle_trail_3m": "orb_ema_stack_3m",
    "orb_ema_stack_psar_supercycle_3m": "orb_ema_stack_3m",
    "higher_tf_orb_ema_stack_supercycle_trail_3m": "higher_tf_orb_ema_stack_3m",
    "higher_tf_orb_ema_stack_psar_supercycle_3m": "higher_tf_orb_ema_stack_3m",
    "rsi_bull_divergence_supercycle_trail_3m": "rsi_bull_divergence_3m",
    "rsi_bull_divergence_psar_supercycle_3m": "rsi_bull_divergence_3m",
    "higher_tf_rsi_bull_divergence_supercycle_trail_3m": "higher_tf_rsi_bull_divergence_3m",
    "higher_tf_rsi_bull_divergence_psar_supercycle_3m": "higher_tf_rsi_bull_divergence_3m",
    "rsi_bull_supercycle_trail_15m": "rsi_bull_regime_trail_15m",
    "rsi_bull_psar_supercycle_15m": "rsi_bull_regime_trail_15m",
    "higher_tf_rsi_bull_supercycle_trail_15m": "higher_tf_rsi_bull_regime_trail_15m",
    "higher_tf_rsi_bull_psar_supercycle_15m": "higher_tf_rsi_bull_regime_trail_15m",
    "rsi_ema_supercycle_trail_3m": "rsi_ema_pullback_3m",
    "rsi_ema_psar_supercycle_3m": "rsi_ema_pullback_3m",
    "higher_tf_rsi_ema_supercycle_trail_3m": "higher_tf_rsi_ema_pullback_3m",
    "higher_tf_rsi_ema_psar_supercycle_3m": "higher_tf_rsi_ema_pullback_3m",
    "stoch_bull_divergence_supercycle_trail_3m": "stoch_bull_divergence_3m",
    "stoch_bull_divergence_psar_supercycle_3m": "stoch_bull_divergence_3m",
    "higher_tf_stoch_bull_divergence_supercycle_trail_3m": "higher_tf_stoch_bull_divergence_3m",
    "higher_tf_stoch_bull_divergence_psar_supercycle_3m": "higher_tf_stoch_bull_divergence_3m",
    "volume_spike_supercycle_trail_3m": "volume_spike_reclaim_3m",
    "volume_spike_psar_supercycle_3m": "volume_spike_reclaim_3m",
    "higher_tf_volume_spike_supercycle_trail_3m": "higher_tf_volume_spike_reclaim_3m",
    "higher_tf_volume_spike_psar_supercycle_3m": "higher_tf_volume_spike_reclaim_3m",
    "vwap_supercycle_trail_15m": "vwap_compression_breakout_15m",
    "vwap_psar_supercycle_15m": "vwap_compression_breakout_15m",
    "higher_tf_vwap_supercycle_trail_15m": "higher_tf_vwap_compression_breakout_15m",
    "higher_tf_vwap_psar_supercycle_15m": "higher_tf_vwap_compression_breakout_15m",
    "vwap_adaptive_supercycle_trail_15m": "vwap_adaptive_exit_regime_15m",
    "vwap_adaptive_psar_supercycle_15m": "vwap_adaptive_exit_regime_15m",
    "higher_tf_vwap_adaptive_supercycle_trail_15m": "higher_tf_vwap_adaptive_exit_regime_15m",
    "higher_tf_vwap_adaptive_psar_supercycle_15m": "higher_tf_vwap_adaptive_exit_regime_15m",
    "orb_adaptive_supercycle_trail_15m": "orb_adaptive_exit_regime_15m",
    "orb_adaptive_psar_supercycle_15m": "orb_adaptive_exit_regime_15m",
    "higher_tf_orb_adaptive_supercycle_trail_15m": "higher_tf_orb_adaptive_exit_regime_15m",
    "higher_tf_orb_adaptive_psar_supercycle_15m": "higher_tf_orb_adaptive_exit_regime_15m",
}


def test_variant_templates_have_direct_or_alias_root_templates() -> None:
    template_ids = {
        path.name.removesuffix(".kis.yaml")
        for path in TEMPLATES_DIR.glob("*.kis.yaml")
    }
    missing: list[str] = []

    for variant_id, alias_root in sorted(VARIANT_ALIAS_ROOT_CASES.items()):
        if variant_id not in template_ids:
            missing.append(f"missing variant template {variant_id}")
            continue
        if alias_root not in template_ids:
            missing.append(f"{variant_id} -> alias root {alias_root} missing from templates")

    assert not missing, "\n".join(missing)
