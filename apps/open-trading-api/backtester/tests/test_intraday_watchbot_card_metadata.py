from pathlib import Path
import json

import yaml


REPO_ROOT = Path(__file__).resolve().parents[4]
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"
MATRIX_PATH = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"

REQUIRED_FIELDS = ["signal_timeframe", "time_window", "execution_costs", "note"]


def test_validation_backed_intraday_templates_have_required_watchbot_metadata() -> None:
    matrix = json.loads(MATRIX_PATH.read_text(encoding="utf-8"))
    template_ids = {
        case["strategy_id"]
        for case in [
            *matrix.get("backtest_smoke_cases", []),
            *matrix.get("watchbot_invariant_cases", []),
        ]
    }
    missing: list[str] = []

    for template_id in sorted(template_ids):
        template_path = TEMPLATES_DIR / f"{template_id}.kis.yaml"
        doc = yaml.safe_load(template_path.read_text(encoding="utf-8")) or {}
        block = doc.get("watch_bot") or {}
        for field in REQUIRED_FIELDS:
            if field not in block:
                missing.append(f"{template_id} -> missing {field}")

    assert not missing, "\n".join(missing)
