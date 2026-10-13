from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOC_PATH = (
    REPO_ROOT
    / "docs"
    / "implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"


DOCUMENT_PRESET_ALIAS_MAP = {
    "3m_bb_volume_breakout": "bb_volume_breakout_3m",
    "3m_rsi_ema_pullback": "rsi_ema_pullback_3m",
    "3m_opening_range_reclaim": "opening_range_reclaim_3m",
    "3m_macd_divergence_reversal": "macd_bull_divergence_3m",
    "15m_vwap_compression_breakout": "vwap_compression_breakout_15m",
    "15m_ma20_stoch_pullback": "ma20_stoch_pullback_15m",
    "15m_orb_supercycle_trail": "orb_supercycle_trail_15m",
}


def test_document_strategy_aliases_map_to_existing_templates() -> None:
    doc_text = DOC_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for alias, template_id in DOCUMENT_PRESET_ALIAS_MAP.items():
        if f"`{alias}`" not in doc_text:
            failures.append(f"document missing alias {alias}")
        if f"`{template_id}`" not in doc_text:
            failures.append(f"document missing resolved template id {template_id}")
        if not (TEMPLATES_DIR / f"{template_id}.kis.yaml").exists():
            failures.append(f"missing template file for {template_id}")

    assert not failures, "\n".join(failures)
