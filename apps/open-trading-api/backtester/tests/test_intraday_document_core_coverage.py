from pathlib import Path
import json


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
OPEN_TRADING_API_ROOT = BACKTESTER_ROOT.parent
FRONTEND_ROOT = OPEN_TRADING_API_ROOT / "strategy_builder" / "frontend" / "src"

DOC_CORE_PRESET_IDS = {
    "bb_volume_breakout_3m",
    "rsi_ema_pullback_3m",
    "opening_range_reclaim_3m",
    "macd_bull_divergence_3m",
    "vwap_compression_breakout_15m",
    "ma20_stoch_pullback_15m",
    "orb_supercycle_trail_15m",
}

DOC_CORE_INDICATOR_IDS = {
    "volume_ratio",
    "volume_sma",
    "opening_range",
    "macd_divergence",
    "rsi_regime",
    "supercycle_regime",
    "ema_distance_pct",
    "range_compression",
}


def _read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_document_core_indicator_ids_exist_across_engine_builder_and_backtester():
    combined = "\n".join(
        [
            _read_text(OPEN_TRADING_API_ROOT / "core-engine-rust" / "src" / "strategy.rs"),
            _read_text(BACKTESTER_ROOT / "kis_backtest" / "core" / "indicator.py"),
            _read_text(FRONTEND_ROOT / "lib" / "builder" / "constants.ts"),
        ]
    )
    missing = sorted(indicator_id for indicator_id in DOC_CORE_INDICATOR_IDS if indicator_id not in combined)
    assert not missing, f"document core indicators missing from shared paths: {missing}"


def test_document_core_risk_fields_exist_in_builder_edit_and_round_trip_paths():
    combined = "\n".join(
        [
            _read_text(FRONTEND_ROOT / "types" / "builder.ts"),
            _read_text(
                FRONTEND_ROOT
                / "components"
                / "board"
                / "builder"
                / "editors"
                / "RiskManager.tsx"
            ),
            _read_text(FRONTEND_ROOT / "lib" / "builder" / "yamlImporter.ts"),
            _read_text(FRONTEND_ROOT / "lib" / "builder" / "yamlSerializer.ts"),
        ]
    )
    required_tokens = [
        "timeStop",
        "entryWindow",
        # 계약 1.2: adaptiveExit·inhibitExitWhenBull 삭제 → 수익 보호·하루 매수 횟수
        "profitProtect",
        "regimeGuard",
        "activationProfitPct",
        "maxDailyBuysPerSymbol",
    ]
    missing = sorted(token for token in required_tokens if token not in combined)
    assert not missing, f"document core risk UI tokens missing from builder paths: {missing}"


def test_document_core_presets_exist_with_risk_and_watchbot_metadata():
    missing_files = []
    missing_metadata = []

    for preset_id in sorted(DOC_CORE_PRESET_IDS):
        path = BACKTESTER_ROOT / "templates_experimental" / f"{preset_id}.kis.yaml"
        if not path.exists():
            missing_files.append(str(path))
            continue
        text = _read_text(path)
        if "risk:" not in text or "watch_bot:" not in text:
            missing_metadata.append(preset_id)

    assert not missing_files, f"document core preset files missing: {missing_files}"
    assert not missing_metadata, f"document core preset metadata missing risk/watch_bot blocks: {missing_metadata}"


def test_document_core_presets_are_covered_by_validation_matrix():
    matrix = json.loads(_read_text(BACKTESTER_ROOT / "validation" / "intraday_preset_matrix.json"))
    backtest_ids = {case["strategy_id"] for case in matrix["backtest_smoke_cases"]}
    watchbot_ids = {case["strategy_id"] for case in matrix["watchbot_invariant_cases"]}

    missing_backtest = sorted(DOC_CORE_PRESET_IDS - backtest_ids)
    missing_watchbot = sorted(DOC_CORE_PRESET_IDS - watchbot_ids)

    assert not missing_backtest, f"document core presets missing from backtest smoke matrix: {missing_backtest}"
    assert not missing_watchbot, f"document core presets missing from watch-bot invariant matrix: {missing_watchbot}"
