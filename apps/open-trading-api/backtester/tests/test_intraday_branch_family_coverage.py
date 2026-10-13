from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"


EMA_SPECIAL_CASES = {
    "opening_range_ema_trail_3m": (
        "opening_range_ema_supercycle_reclaim_3m",
        "opening_range_ema_psar_supercycle_reclaim_3m",
    ),
    "higher_tf_orb_ema_trail_reclaim_3m": (
        "higher_tf_orb_ema_supercycle_reclaim_3m",
        "higher_tf_orb_ema_psar_supercycle_reclaim_3m",
    ),
}

ATR_SPECIAL_CASES = {
    "opening_range_atr_trail_3m": (
        "opening_range_atr_supercycle_reclaim_3m",
        "opening_range_atr_psar_supercycle_reclaim_3m",
    ),
    "higher_tf_orb_atr_trail_reclaim_3m": (
        "higher_tf_orb_atr_supercycle_reclaim_3m",
        "higher_tf_orb_atr_psar_supercycle_reclaim_3m",
    ),
}

ROOT_TRAIL_SPECIAL_CASES = {
    "rsi_bull_regime_trail_15m": (
        "rsi_bull_supercycle_trail_15m",
        "rsi_bull_psar_supercycle_15m",
    ),
    "higher_tf_rsi_bull_regime_trail_15m": (
        "higher_tf_rsi_bull_supercycle_trail_15m",
        "higher_tf_rsi_bull_psar_supercycle_15m",
    ),
}


def _template_ids() -> set[str]:
    ids: set[str] = set()
    for path in TEMPLATES_DIR.glob("*.kis.yaml"):
        ids.add(path.name.removesuffix(".kis.yaml"))
    return ids


def _expected_ema_variants(template_id: str) -> tuple[str, str]:
    if template_id in EMA_SPECIAL_CASES:
        return EMA_SPECIAL_CASES[template_id]
    return (
        template_id.replace("_ema_trail_", "_ema_supercycle_trail_", 1),
        template_id.replace("_ema_trail_", "_ema_psar_supercycle_", 1),
    )


def _expected_atr_variants(template_id: str) -> tuple[str, str]:
    if template_id in ATR_SPECIAL_CASES:
        return ATR_SPECIAL_CASES[template_id]
    return (
        template_id.replace("_atr_trail_", "_atr_supercycle_", 1),
        template_id.replace("_atr_trail_", "_atr_psar_supercycle_", 1),
    )


def _expected_root_trail_variants(template_id: str) -> tuple[str, str]:
    if template_id in ROOT_TRAIL_SPECIAL_CASES:
        return ROOT_TRAIL_SPECIAL_CASES[template_id]
    return (
        template_id.replace("_trail_", "_supercycle_trail_", 1),
        template_id.replace("_trail_", "_psar_supercycle_", 1),
    )


def test_intraday_root_trail_families_have_supercycle_and_psar_variants() -> None:
    template_ids = _template_ids()
    missing: list[str] = []

    for template_id in sorted(template_ids):
        if "_trail_" not in template_id:
            continue
        if any(
            marker in template_id
            for marker in (
                "_ema_trail_",
                "_atr_trail_",
                "_supercycle_trail_",
                "_adaptive_",
            )
        ):
            continue
        expected_supercycle, expected_psar = _expected_root_trail_variants(template_id)
        if expected_supercycle not in template_ids:
            missing.append(f"{template_id} -> missing {expected_supercycle}")
        if expected_psar not in template_ids:
            missing.append(f"{template_id} -> missing {expected_psar}")

    assert not missing, "\n".join(missing)


def test_intraday_ema_trail_families_have_supercycle_and_psar_variants() -> None:
    template_ids = _template_ids()
    missing: list[str] = []

    for template_id in sorted(template_ids):
        if "_ema_trail_" not in template_id:
            continue
        expected_supercycle, expected_psar = _expected_ema_variants(template_id)
        if expected_supercycle not in template_ids:
            missing.append(f"{template_id} -> missing {expected_supercycle}")
        if expected_psar not in template_ids:
            missing.append(f"{template_id} -> missing {expected_psar}")

    assert not missing, "\n".join(missing)


def test_intraday_atr_trail_families_have_supercycle_and_psar_variants() -> None:
    template_ids = _template_ids()
    missing: list[str] = []

    for template_id in sorted(template_ids):
        if "_atr_trail_" not in template_id:
            continue
        expected_supercycle, expected_psar = _expected_atr_variants(template_id)
        if expected_supercycle not in template_ids:
            missing.append(f"{template_id} -> missing {expected_supercycle}")
        if expected_psar not in template_ids:
            missing.append(f"{template_id} -> missing {expected_psar}")

    assert not missing, "\n".join(missing)
