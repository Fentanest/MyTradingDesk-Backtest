from pathlib import Path
import json


REPO_ROOT = Path(__file__).resolve().parents[4]
TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"
MATRIX_PATH = Path(__file__).resolve().parents[1] / "validation" / "intraday_preset_matrix.json"


DOCUMENT_RECOMMENDED_PRESETS = {
    "3m_bb_volume_breakout": "bb_volume_breakout_3m",
    "3m_opening_range_reclaim": "opening_range_reclaim_3m",
    "15m_ma20_stoch_pullback": "ma20_stoch_pullback_15m",
    "15m_orb_supercycle_trail": "orb_supercycle_trail_15m",
}


def test_document_recommended_bundle_remains_in_the_experimental_validation_pack() -> None:
    # 359ae806 retired this research pack from the default runtime/UI catalog.
    # Its surviving contract is offline reproducibility: each documented root
    # must keep a template and both validation paths.
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    backtest_ids = {entry["strategy_id"] for entry in matrix["backtest_smoke_cases"]}
    watchbot_ids = {entry["strategy_id"] for entry in matrix["watchbot_invariant_cases"]}

    failures: list[str] = []

    for alias, template_id in DOCUMENT_RECOMMENDED_PRESETS.items():
        template_path = TEMPLATES_DIR / f"{template_id}.kis.yaml"

        if not template_path.exists():
            failures.append(f"{alias} -> missing template {template_id}")
        if template_id not in backtest_ids:
            failures.append(f"{alias} -> missing backtest matrix case for {template_id}")
        if template_id not in watchbot_ids:
            failures.append(f"{alias} -> missing watch-bot invariant case for {template_id}")

    assert not failures, "\n".join(failures)
