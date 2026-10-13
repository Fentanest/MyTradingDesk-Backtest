from pathlib import Path
import json


REPO_ROOT = Path(__file__).resolve().parents[4]
BACKTESTER_ROOT = REPO_ROOT / "apps" / "open-trading-api" / "backtester"
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"
MATRIX_PATH = BACKTESTER_ROOT / "validation" / "intraday_preset_matrix.json"


DOC_CORE_PRESET_IDS = {
    "bb_volume_breakout_3m",
    "rsi_ema_pullback_3m",
    "opening_range_reclaim_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}


def test_document_core_presets_remain_in_the_experimental_validation_surfaces() -> None:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    backtest_ids = {case["strategy_id"] for case in matrix["backtest_smoke_cases"]}
    watchbot_ids = {case["strategy_id"] for case in matrix["watchbot_invariant_cases"]}
    failures: list[str] = []

    # 359ae806 intentionally removed this research bundle from the default UI
    # catalog.  Preserve its executable template + offline validation evidence.
    for preset_id in sorted(DOC_CORE_PRESET_IDS):
        if not (TEMPLATES_DIR / f"{preset_id}.kis.yaml").exists():
            failures.append(f"missing experimental template for {preset_id}")
        if preset_id not in backtest_ids:
            failures.append(f"missing backtest evidence for {preset_id}")
        if preset_id not in watchbot_ids:
            failures.append(f"missing watch-bot evidence for {preset_id}")

    assert not failures, "\n".join(failures)
