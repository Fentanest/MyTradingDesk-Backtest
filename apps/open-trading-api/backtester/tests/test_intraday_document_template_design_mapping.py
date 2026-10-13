from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"

DOCUMENT_SECTION_7_TEMPLATE_REPRESENTATIVES = {
    "## 7.1 3분봉 거래량 볼린저 돌파": "bb_volume_breakout_3m",
    "## 7.2 3분봉 RSI + EMA 눌림목": "rsi_ema_pullback_3m",
    "## 7.3 3분봉 장초 ORB + 정배열 전환": "opening_range_reclaim_3m",
    "## 7.4 3분봉 MACD divergence reversal": "macd_bull_divergence_3m",
    "## 7.5 15분봉 VWAP + 수렴 돌파": "vwap_compression_breakout_15m",
    "## 7.6 15분봉 20이평 지지 + 스토캐스틱 슬로우": "ma20_stoch_pullback_15m",
    "## 7.7 15분봉 ORB + 슈퍼사이클 trailing": "orb_supercycle_trail_15m",
}


def test_document_section_7_template_designs_remain_mapped_to_representative_presets() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for section_heading, preset_id in DOCUMENT_SECTION_7_TEMPLATE_REPRESENTATIVES.items():
        if section_heading not in document_text:
            failures.append(f"missing section 7 heading in document: {section_heading}")
        if preset_id not in document_text:
            failures.append(f"missing representative preset id in section 7 document text: {preset_id}")
        if not (TEMPLATES_DIR / f"{preset_id}.kis.yaml").exists():
            failures.append(f"missing representative template file for section 7: {preset_id}")

    assert not failures, "\n".join(failures)
