from pathlib import Path
import json


MATRIX_PATH = Path(__file__).resolve().parents[1] / "validation" / "intraday_preset_matrix.json"


WATCHBOT_REQUIREMENT_CASES = {
    "completed_bar_and_no_duplicate": {
        "bb_volume_breakout_3m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
        },
        "opening_range_reclaim_3m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
        },
        "rsi_ema_pullback_3m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
        },
        "vwap_compression_breakout_15m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
        },
    },
    "time_window_and_force_exit": {
        "opening_range_reclaim_3m": {
            "time_window_guard mirrors watchbot time window",
            "early-session entry window is applied",
        },
        "vwap_compression_breakout_15m": {
            "time_window_guard mirrors watchbot time window",
            "allow_overnight false requires force_exit_at_hhmm",
        },
        "orb_supercycle_trail_15m": {
            "time_window_guard mirrors watchbot time window",
            "force_exit_at_hhmm applies when overnight is disabled",
        },
    },
    "adaptive_trail_inhibits_plain_take_profit": {
        "adaptive_exit_regime_15m": {
            "adaptive trail state is persisted",
            "regime state is persisted",
            "plain take-profit remains inhibited after adaptive trail activation",
        },
        "higher_tf_adaptive_exit_regime_15m": {
            "adaptive trail state is persisted",
            "regime state is persisted",
            "plain take-profit remains inhibited after adaptive trail activation",
        },
    },
}


def test_document_watchbot_execution_requirements_are_covered_by_validation_manifest() -> None:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    watchbot_cases = {
        entry["strategy_id"]: set(entry.get("checks", []))
        for entry in matrix["watchbot_invariant_cases"]
    }
    failures: list[str] = []

    for requirement, strategies in WATCHBOT_REQUIREMENT_CASES.items():
        for strategy_id, expected_checks in strategies.items():
            actual_checks = watchbot_cases.get(strategy_id)
            if actual_checks is None:
                failures.append(f"{requirement}: missing watch-bot invariant case for {strategy_id}")
                continue
            missing_checks = sorted(expected_checks - actual_checks)
            if missing_checks:
                failures.append(
                    f"{requirement}: {strategy_id} missing checks {missing_checks}"
                )

    assert not failures, "\n".join(failures)
