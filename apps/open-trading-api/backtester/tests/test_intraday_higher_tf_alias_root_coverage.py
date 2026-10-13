from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"

HIGHER_TF_ALIAS_ROOT_CASES = {
    "higher_tf_orb_reclaim_3m": "opening_range_reclaim_3m",
    "higher_tf_orb_supercycle_reclaim_3m": "opening_range_supercycle_reclaim_3m",
    "higher_tf_orb_psar_supercycle_reclaim_3m": "opening_range_psar_supercycle_reclaim_3m",
    "higher_tf_orb_atr_trail_reclaim_3m": "opening_range_atr_trail_3m",
    "higher_tf_orb_atr_supercycle_reclaim_3m": "opening_range_atr_supercycle_reclaim_3m",
    "higher_tf_orb_atr_psar_supercycle_reclaim_3m": "opening_range_atr_psar_supercycle_reclaim_3m",
    "higher_tf_orb_ema_trail_reclaim_3m": "opening_range_ema_trail_3m",
    "higher_tf_orb_ema_supercycle_reclaim_3m": "opening_range_ema_supercycle_reclaim_3m",
    "higher_tf_orb_ema_psar_supercycle_reclaim_3m": "opening_range_ema_psar_supercycle_reclaim_3m",
    "higher_tf_orb_adaptive_reclaim_3m": "opening_range_adaptive_exit_3m",
    "higher_tf_orb_adaptive_supercycle_reclaim_3m": "opening_range_adaptive_supercycle_trail_3m",
    "higher_tf_orb_adaptive_psar_supercycle_reclaim_3m": "opening_range_adaptive_psar_supercycle_3m",
    "higher_tf_regime_pullback_3m": "rsi_ema_pullback_3m",
}


def test_higher_tf_templates_have_direct_or_alias_root_templates() -> None:
    template_ids = {
        path.name.removesuffix(".kis.yaml")
        for path in TEMPLATES_DIR.glob("*.kis.yaml")
    }
    missing: list[str] = []

    for template_id in sorted(template_ids):
        if not template_id.startswith("higher_tf_"):
            continue
        direct_root = template_id.removeprefix("higher_tf_")
        if direct_root in template_ids:
            continue
        alias_root = HIGHER_TF_ALIAS_ROOT_CASES.get(template_id)
        if alias_root is None:
            missing.append(
                f"{template_id} -> missing direct root {direct_root} and no alias-root mapping declared"
            )
            continue
        if alias_root not in template_ids:
            missing.append(
                f"{template_id} -> alias root {alias_root} missing from templates"
            )

    assert not missing, "\n".join(missing)
