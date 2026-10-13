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
        "builder.desktop.spec.ts",
        "builder.mobile.spec.ts",
        "indices.desktop.spec.ts",
        "navigation-rail.spec.ts",
        "retired-routes.desktop.spec.ts",
        "backtester.mobile.spec.ts",
        "workspace.mobile.spec.ts",
    }.issubset(names)


def test_desktop_specs_cover_each_promoted_workspace():
    # 미장은 수동 4세션 버튼 대신 서버의 활성 세션 권위와 불명 상태를 표시한다.

    assert "/trading/builder" in _read("builder.desktop.spec.ts")
    assert "/backtest/backtest" in _read("backtester.desktop.spec.ts")
    assert "/trading/markets/indices" in _read("indices.desktop.spec.ts")

    navigation = _read("navigation-rail.spec.ts")
    for path in (
        "/trading/markets/candle-store",
        "/trading/system/status",
        "/trading/builder",
        "/backtest/backtest",
    ):
        assert path in navigation
    assert 'data-nav-id="${route.id}"' in navigation
    assert "TRACK_F_SCREENSHOT_DIR" in navigation
    assert "expectRailOutsideContent" in navigation


def test_retired_ui_routes_have_explicit_redirect_or_404_contracts():
    source = _read("retired-routes.desktop.spec.ts")
    for path in (
        "/trading/design-preview",
        "/trading/execute",
        "/trading/realtime",
        "/trading/markets/ops",
        "/trading/builder/wiki",
    ):
        assert path in source
    assert "toBe(307)" in source
    assert 'toBe("/trading/builder")' in source
    assert "toBe(404)" in source


def test_mutating_e2e_paths_are_opt_in_and_live_writes_are_absent():
    builder = _read("builder.desktop.spec.ts")
    builder_mobile = _read("builder.mobile.spec.ts")
    assert 'BUILDER_MUTATION_E2E !== "1"' in builder
    assert 'BUILDER_MUTATION_E2E !== "1"' in builder_mobile


def test_playwright_config_keeps_separate_desktop_and_mobile_projects():
    config = (ROOT / "tests" / "e2e" / "playwright.config.ts").read_text(
        encoding="utf-8"
    )
    assert 'name: "desktop-chromium"' in config
    assert 'name: "mobile-chromium"' in config
    assert "Pixel 7" in config


def test_mobile_specs_cover_navigation_layout_and_overflow_contracts():
    workspace = _read("workspace.mobile.spec.ts")
    backtester = _read("backtester.mobile.spec.ts")
    builder = _read("builder.mobile.spec.ts")

    # Phase-3가 추가한 system-status와 portfolio를 포함한 전역 registry 14면이 정본이다.
    # 모바일도 미장 세션 상태를 표시하고, 세션 영역과 페이지의 가로 넘침을 막는다.

    assert ".ds-indices-workbench-grid.has-panel" in workspace
    assert ".ds-indices-side-panel" in workspace
    assert ".ds-indices-chart-shell.is-expanded" in workspace
    assert 'name: "도구"' in workspace
    assert 'link[rel="manifest"]' in workspace
    assert "getRegistrations" in workspace
    assert "/trading/builder" in workspace
    assert "__mytradingdeskSheet" in workspace
    assert "await page.goBack()" in workspace
    assert "expectNoPageOverflow" in workspace

    assert ".ds-backtest-mobile-run-bar" in backtester
    assert ".ds-m-nav-item" in backtester
    assert "width: 920" in backtester
    assert "width: 880" in backtester
    assert "width: 620" in backtester
    assert "width: 590" in backtester
    assert 'name: "모바일 주요 탐색"' in backtester
    assert "expectNoPageOverflow" in backtester


    assert 'name: "조건 2 위로 이동"' in builder
    assert 'name: "조건 1 아래로 이동"' in builder
    assert "toBeGreaterThanOrEqual(44)" in builder
    assert 'toHaveValue("777")' in builder


def test_remaining_e2e_specs_have_no_live_write_opt_in():
    for spec in SPECS.glob("*.spec.ts"):
        source = spec.read_text(encoding="utf-8")
        assert "WATCHBOT_LIVE_MUTATION_E2E" not in source
        assert "X-Confirm-Live" not in source
