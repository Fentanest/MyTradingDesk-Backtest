from pathlib import Path
import json


REPO_ROOT = Path(__file__).resolve().parents[4]
TEMPLATES_DIR = REPO_ROOT / "apps/open-trading-api/backtester/templates_experimental"
PRESET_MATRIX = REPO_ROOT / "apps/open-trading-api/backtester/validation/intraday_preset_matrix.json"


def _template_signal_timeframes() -> dict[str, str]:
    result: dict[str, str] = {}

    for path in TEMPLATES_DIR.glob("*.kis.yaml"):
        template_id = path.name.removesuffix(".kis.yaml")
        lines = path.read_text().splitlines()
        in_watch_bot = False

        for line in lines:
            if not in_watch_bot and line.strip() == "watch_bot:":
                in_watch_bot = True
                continue

            if not in_watch_bot:
                continue

            if line and not line.startswith("  "):
                break

            stripped = line.strip()
            if not stripped.startswith("signal_timeframe:"):
                continue

            result[template_id] = stripped.split(":", 1)[1].strip().strip('"')
            break

    return result


def _matrix_signal_timeframes() -> dict[str, set[str]]:
    data = json.loads(PRESET_MATRIX.read_text())
    result: dict[str, set[str]] = {}

    for section in ("backtest_smoke_cases", "watchbot_invariant_cases"):
        for case in data.get(section, []):
            strategy_id = case.get("strategy_id")
            signal_timeframe = case.get("signal_timeframe")
            if not strategy_id or not signal_timeframe:
                continue
            result.setdefault(strategy_id, set()).add(signal_timeframe)

    return result


def test_experimental_templates_declare_supported_signal_timeframes() -> None:
    template_timeframes = _template_signal_timeframes()
    assert template_timeframes
    invalid = sorted(
        f"{template_id}:{timeframe}"
        for template_id, timeframe in template_timeframes.items()
        if timeframe not in {"3m", "15m"}
    )
    assert not invalid, f"unsupported experimental signal timeframes: {invalid}"


def test_validation_matrix_matches_template_signal_timeframe() -> None:
    template_timeframes = _template_signal_timeframes()
    matrix_timeframes = _matrix_signal_timeframes()
    mismatches: list[str] = []

    for template_id, template_tf in sorted(template_timeframes.items()):
        case_timeframes = matrix_timeframes.get(template_id)
        if not case_timeframes:
            continue
        if case_timeframes != {template_tf}:
            mismatches.append(
                f"{template_id} -> matrix timeframes {sorted(case_timeframes)} != template timeframe {template_tf}"
            )

    assert not mismatches, "\n".join(mismatches)
