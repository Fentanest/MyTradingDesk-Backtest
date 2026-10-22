from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SPECS = ROOT / "tests" / "e2e" / "specs"


def _read(name: str) -> str:
    return (SPECS / name).read_text(encoding="utf-8")


def test_playwright_suite_uses_only_promoted_ui_specs():
    names = {path.name for path in SPECS.glob("*.ts")}
    assert not {name for name in names if name.startswith("smoke.")}
    assert {
        "backtester.desktop.spec.ts",
        "backtester.mobile.spec.ts",
        "branding.desktop.spec.ts",
    }.issubset(names)


def test_e2e_specs_target_only_the_candle_backtester_ui():
    # BT-P3: the strategy-builder UI (/trading/*) is deleted (user decision 9).
    # The builder/indices/navigation/settings/candle-store(/trading) specs were
    # retired with it, so no spec may address that route family again.
    for spec in SPECS.glob("*.ts"):
        source = spec.read_text(encoding="utf-8")
        assert "/trading/" not in source, spec.name
        assert "strategy_builder" not in source, spec.name


def test_desktop_specs_cover_the_backtester_workspace():
    assert "/backtest/backtest" in _read("backtester.desktop.spec.ts")


def test_playwright_config_keeps_separate_desktop_and_mobile_projects():
    config = (ROOT / "tests" / "e2e" / "playwright.config.ts").read_text(
        encoding="utf-8"
    )
    assert 'name: "desktop-chromium"' in config
    assert 'name: "mobile-chromium"' in config
    assert "Pixel 7" in config


def test_mobile_specs_cover_backtester_layout_and_overflow_contracts():
    backtester = _read("backtester.mobile.spec.ts")

    assert ".ds-backtest-mobile-run-bar" in backtester
    assert ".ds-m-nav-item" in backtester
    assert "width: 920" in backtester
    assert "width: 880" in backtester
    assert "width: 620" in backtester
    assert "width: 590" in backtester
    assert 'name: "모바일 주요 탐색"' in backtester
    assert "expectNoPageOverflow" in backtester


def test_remaining_e2e_specs_have_no_live_write_opt_in():
    for spec in SPECS.glob("*.spec.ts"):
        source = spec.read_text(encoding="utf-8")
        assert "WATCHBOT_LIVE_MUTATION_E2E" not in source
        assert "X-Confirm-Live" not in source
