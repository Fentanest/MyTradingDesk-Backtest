from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"
ROOT_BRANCH_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_representative_branch_coverage.py"
)
HIGHER_TF_BRANCH_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_representative_higher_tf_branch_coverage.py"
)
HIGHER_TF_SURFACE_GUARD = (
    REPO_ROOT
    / "apps/open-trading-api/backtester/tests/test_intraday_document_representative_higher_tf_surface_coverage.py"
)

REPRESENTATIVE_ROOT_TO_HIGHER_TF = {
    "bb_volume_breakout_3m": "higher_tf_bb_volume_breakout_3m",
    "rsi_ema_pullback_3m": "higher_tf_rsi_ema_pullback_3m",
    "opening_range_reclaim_3m": "higher_tf_orb_reclaim_3m",
    "macd_bull_divergence_3m": "higher_tf_macd_bull_divergence_3m",
    "vwap_compression_breakout_15m": "higher_tf_vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m": "higher_tf_ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m": "higher_tf_orb_supercycle_trail_15m",
}


def test_document_representative_root_presets_map_to_higher_tf_anchor_presets() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    root_guard_text = ROOT_BRANCH_GUARD.read_text(encoding="utf-8")
    higher_tf_branch_text = HIGHER_TF_BRANCH_GUARD.read_text(encoding="utf-8")
    higher_tf_surface_text = HIGHER_TF_SURFACE_GUARD.read_text(encoding="utf-8")
    failures: list[str] = []

    for root_id, higher_tf_id in sorted(REPRESENTATIVE_ROOT_TO_HIGHER_TF.items()):
        if root_id not in document_text:
            failures.append(f"document missing representative root preset id: {root_id}")
        if higher_tf_id not in document_text:
            failures.append(f"document missing representative higher_tf preset id: {higher_tf_id}")
        if not (TEMPLATES_DIR / f"{root_id}.kis.yaml").exists():
            failures.append(f"missing representative root template file: {root_id}")
        if not (TEMPLATES_DIR / f"{higher_tf_id}.kis.yaml").exists():
            failures.append(f"missing representative higher_tf template file: {higher_tf_id}")
        if root_id not in root_guard_text:
            failures.append(f"root representative branch guard missing preset id: {root_id}")
        if higher_tf_id not in higher_tf_branch_text:
            failures.append(f"higher_tf representative branch guard missing preset id: {higher_tf_id}")
        if higher_tf_id not in higher_tf_surface_text:
            failures.append(f"higher_tf representative surface guard missing preset id: {higher_tf_id}")

    assert not failures, "\n".join(failures)
