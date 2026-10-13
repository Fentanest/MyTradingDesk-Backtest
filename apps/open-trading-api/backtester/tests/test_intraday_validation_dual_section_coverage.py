from collections import Counter
from pathlib import Path
import re


VALIDATION_MATRIX_PATH = Path(__file__).resolve().parents[1] / "validation" / "intraday_preset_matrix.json"


def test_intraday_validation_matrix_has_backtest_and_watchbot_entries_for_each_strategy() -> None:
    text = VALIDATION_MATRIX_PATH.read_text(encoding="utf-8")
    counts = Counter(re.findall(r'"strategy_id":\s*"([^"]+)"', text))

    missing: list[str] = []
    for strategy_id in sorted(counts):
        if not strategy_id.endswith(("_3m", "_15m")):
            continue
        if counts[strategy_id] != 2:
            missing.append(f"{strategy_id} -> expected 2 validation entries, found {counts[strategy_id]}")

    assert not missing, "\n".join(missing)
