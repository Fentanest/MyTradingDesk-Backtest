"""Track F global navigation registry, rail, and shell integration contracts.

The source registry is the page-listing authority and the two generated mirrors
must remain byte-identical. A fixed overlay and data-hook subscription were
rejected because they would overlap mobile order controls and join the desk's
high-frequency render path. N13 stage3 keeps portfolio page reads tokenless
and automatic; manual capture authentication remains an API-only boundary.
Requiring its removed confirmation/token controls on the page is rejected.
"""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
OPEN_API = ROOT / "apps" / "open-trading-api"
SHARED = OPEN_API / "frontend-shared" / "src"
WORKSPACE = OPEN_API / "strategy_builder" / "frontend" / "src"
BACKTESTER = OPEN_API / "backtester" / "frontend" / "src"


EXPECTED_PAGES = {
    "market-indices": "/trading/markets/indices",
    "market-candle-store": "/trading/markets/candle-store",
    "system-status": "/trading/system/status",
    "settings": "/trading/settings",
    "builder": "/trading/builder",
    "backtest": "/backtest/backtest",
}


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_global_navigation_registry_lists_every_top_level_page_once():
    source = _read(SHARED / "nav" / "services.ts")
    navigation = source[
        source.index("export const GLOBAL_NAVIGATION: GlobalNavigationEntry[]") :
        source.index("export const GLOBAL_NAVIGATION_BY_ID")
    ]

    assert "export const GLOBAL_NAVIGATION" in source
    assert "currentGlobalNavigationId" in source
    for page_id, public_path in EXPECTED_PAGES.items():
        assert navigation.count(f'id: "{page_id}"') == 1
        assert navigation.count(f'path: "{public_path}"') == 1


def test_global_rail_is_static_and_has_no_market_or_session_data_dependency():
    source = _read(SHARED / "nav" / "GlobalNavRail.tsx")

    assert "memo(function GlobalNavRail" in source
    assert "GLOBAL_NAVIGATION.map" in source
    assert 'data-testid="global-nav-rail"' in source
    assert 'data-testid="global-nav-content"' in source
    assert 'node.scrollIntoView({ block: "nearest", inline: "center" })' in source
    assert "if (onNavigate) onNavigate(navigate)" in source
    for forbidden in (
        "useState",
        "useEffect",
        "useDesk",
        "/api/",
        "session-cache",
        "EventSource",
        "WebSocket",
    ):
        assert forbidden not in source


def test_global_rail_source_is_synced_to_both_frontends():
    source = _read(SHARED / "nav" / "GlobalNavRail.tsx")
    for frontend in (WORKSPACE, BACKTESTER):
        generated = _read(
            frontend / "generated" / "frontend-shared" / "nav" / "GlobalNavRail.tsx"
        )
        assert generated == source


def test_wts_formal_shells_mount_shared_navigation_but_candle_backtester_does_not():
    shell_paths = (
        WORKSPACE / "components" / "board" / "BoardShell.tsx",
    )
    for path in shell_paths:
        source = _read(path)
        assert "GlobalNavFrame" in source, path
        assert "@/generated/frontend-shared/nav/GlobalNavRail" in source, path

    # SPLIT-P5G §10: 존재하는 캔들 프로젝트 셸은 WTS 공용 탐색 틀을 붙이지 않는다.
    backtester = _read(BACKTESTER / "components" / "layout" / "BacktesterShell.tsx")
    assert "GlobalNavFrame" not in backtester
    assert "@/generated/frontend-shared/nav/GlobalNavRail" not in backtester


def test_candle_store_is_admitted_and_uses_the_formal_board_shell():
    flavor = _read(WORKSPACE / "lib" / "app-flavor.ts")
    registry = _read(SHARED / "nav" / "services.ts")
    board_shell = _read(WORKSPACE / "components" / "board" / "BoardShell.tsx")
    candle = _read(WORKSPACE / "components" / "markets" / "CandleIngestionPanel.tsx")

    assert '"/markets/candle-store"' in flavor
    assert 'appPath: "/markets/candle-store"' in registry
    assert "BOARD_MENU_GROUPS" not in board_shell
    assert 'backHref = "/builder"' in board_shell
    assert 'currentGlobalNavigationId(active) ?? "builder"' in board_shell
    assert "MobileWorkspaceNav" not in board_shell
    assert not (WORKSPACE / "components" / "board" / "MobileWorkspaceNav.tsx").exists()
    assert '<BoardShell' in candle
    assert 'active="/markets/candle-store"' in candle


def test_system_status_is_admitted_and_operator_token_is_memory_only():
    flavor = _read(WORKSPACE / "lib" / "app-flavor.ts")
    registry = _read(SHARED / "nav" / "services.ts")
    panel = _read(WORKSPACE / "components" / "system" / "SystemStatusPanel.tsx")
    client = _read(WORKSPACE / "lib" / "api" / "system-status.ts")

    assert '"/system/status"' in flavor
    assert 'appPath: "/system/status"' in registry
    assert '<BoardShell' in panel
    assert 'active="/system/status"' in panel
    assert "15_000" in panel
    assert 'document.visibilityState === "visible"' in panel
    assert 'type="password"' in panel
    assert "실계좌 안전 경계 — 수동 검증 제외" in panel
    assert "키움 실계좌에는 자동·수동 live ping을 실행하지 않습니다." in panel
    assert "캔들 백필 제어" in panel
    assert "1. 실행 확인 요청" in panel
    assert "2. 백필 {ACTION_LABELS[action]} 실행" in panel
    for source in (panel, client):
        assert "localStorage.setItem" not in source
        assert "sessionStorage.setItem" not in source
        assert "localStorage.getItem" not in source
        assert "sessionStorage.getItem" not in source




def test_generated_manifest_tracks_the_new_shared_mirrors_exactly():
    drift = _read(ROOT / "scripts" / "check-generated-drift.py")
    for frontend in ("backtester", "strategy_builder"):
        expected = (
            "apps/open-trading-api/"
            f"{frontend}/frontend/src/generated/frontend-shared/nav/GlobalNavRail.tsx"
        )
        assert expected in drift


def test_global_rail_uses_flow_layout_at_both_responsive_modes():
    css = _read(SHARED / "design" / "primitives.css")

    assert ".ds-global-frame" in css
    assert "display: flex" in css
    assert ".ds-global-content" in css
    assert "flex-direction: column" in css
    assert "position: fixed" not in css[css.index("/* ── P5 전역 아이콘 레일"):css.index("/* ── 유틸")]


def test_backtester_keeps_its_separate_sidebar_and_two_item_mobile_nav():
    source = _read(BACKTESTER / "components" / "layout" / "BacktesterShell.tsx")

    assert 'className="ds-sidebar ds-backtester-sidebar"' in source
    assert 'className="ds-backtester-mobile-nav ds-m-nav"' in source
    # SPLIT-P5G §10: 셸은 유지되며 모바일도 백테스트·캔들 관리 두 항목만 탐색한다.
    navigation = source[source.index("const NAV_ITEMS = [") : source.index("] as const;")]
    assert navigation.count("href:") == 2
    assert 'href: "/backtest"' in navigation
    assert 'href: "/markets/candle-store"' in navigation
    assert source.count("NAV_ITEMS.map") == 2
    mobile = source[source.index('<nav className="ds-backtester-mobile-nav') : source.index("</nav>")]
    assert "NAV_ITEMS.map" in mobile
    assert "ds-backtester-mobile-nav-item ds-m-nav-item" in mobile
    assert 'gridTemplateColumns: "repeat(2, minmax(0, 1fr))"' in mobile


def test_remaining_operator_panels_and_clients_keep_tokens_out_of_storage():
    for panel, client in (
        ("components/system/SystemStatusPanel.tsx", "lib/api/system-status.ts"),
        ("components/markets/CandleIngestionPanel.tsx", "lib/api/n7s9-lrh.ts"),
        ("components/settings/PricingSettingsPanel.tsx", "lib/api/pricing.ts"),
    ):
        panel_source = _read(WORKSPACE / panel)
        assert 'type="password"' in panel_source
        assert 'autoComplete="off"' in panel_source
        for source in (panel_source, _read(WORKSPACE / client)):
            for forbidden in ("localStorage.setItem", "sessionStorage.setItem", "localStorage.getItem", "sessionStorage.getItem"):
                assert forbidden not in source
