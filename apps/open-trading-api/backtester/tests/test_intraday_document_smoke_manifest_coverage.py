from __future__ import annotations

import json
from pathlib import Path


MATRIX_PATH = Path(__file__).resolve().parents[1] / "validation" / "intraday_preset_matrix.json"


DOCUMENT_REQUIRED_SMOKE_MANIFEST_CHECKS = {
    "backtest_smoke_cases": {
        "bb_volume_breakout_3m": {
            "interval accepted",
            "volume_ratio resolves",
            "bollinger and ema dependencies resolve",
            "backtest result payload generated",
        },
        "opening_range_reclaim_3m": {
            "opening_range resolves",
            "volume_ratio resolves",
            "entry and exit graph compile",
            "backtest result payload generated",
        },
        "ma20_stoch_pullback_15m": {
            "ema dependencies resolve",
            "stochastic outputs compile",
            "watch_bot time metadata is present",
            "backtest result payload generated",
        },
        "orb_supercycle_trail_15m": {
            "opening_range resolves",
            "supercycle_regime resolves",
            "adaptive_exit resolves",
            "time_window_guard resolves",
            "backtest result payload generated",
        },
    },
    "watchbot_invariant_cases": {
        "bb_volume_breakout_3m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
            "watchbot default time window is visible in selector and form",
            "same-day exit rules remain consistent with preset metadata",
            "bollinger and volume breakout logic compiles in watch-bot runtime",
        },
        "opening_range_reclaim_3m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
            "time_window_guard mirrors watchbot time window",
            "early-session entry window is applied",
            "opening range snapshot is persisted before reclaim entries",
        },
        "ma20_stoch_pullback_15m": {
            "completed bar only evaluation",
            "no duplicate same-bar order",
            "stochastic crossover signal evaluates on completed 15m candles",
            "time_window_guard mirrors watchbot time window",
            "allow_overnight false requires force_exit_at_hhmm",
        },
        "orb_supercycle_trail_15m": {
            "supercycle state is persisted",
            "opening range snapshot is persisted",
            "time_window_guard mirrors watchbot time window",
            "watchbot default time window is visible in selector and form",
            "force_exit_at_hhmm applies when overnight is disabled",
        },
    },
}


def test_document_required_smoke_bundle_has_expected_validation_manifest_checks() -> None:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    failures: list[str] = []

    for section_name, strategies in DOCUMENT_REQUIRED_SMOKE_MANIFEST_CHECKS.items():
        section_entries = {
            entry["strategy_id"]: set(entry.get("checks", []))
            for entry in matrix[section_name]
        }
        for strategy_id, expected_checks in strategies.items():
            actual_checks = section_entries.get(strategy_id)
            if actual_checks is None:
                failures.append(f"{section_name}: missing strategy {strategy_id}")
                continue
            missing_checks = sorted(expected_checks - actual_checks)
            if missing_checks:
                failures.append(
                    f"{section_name}: {strategy_id} missing checks {missing_checks}"
                )

    assert not failures, "\n".join(failures)
