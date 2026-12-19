"""Candle backtester shell layout and operator-panel token boundary contracts.

The WTS shared navigation rail/registry was removed (no runtime consumer in the
candle project); only the shell's own layout frame and the operator panel's
token-storage boundary remain checked here.
"""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
OPEN_API = ROOT / "apps" / "open-trading-api"
SHARED = OPEN_API / "frontend-shared" / "src"
BACKTESTER = OPEN_API / "backtester" / "frontend" / "src"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_shell_frame_uses_flow_layout():
    css = _read(SHARED / "design" / "primitives.css")
    shell = _read(BACKTESTER / "components" / "layout" / "BacktesterShell.tsx")

    # The shell still renders these two classes, so their CSS must stay.
    assert "ds-global-frame" in shell and "ds-global-content" in shell
    assert ".ds-global-frame" in css and ".ds-global-content" in css
    assert "position: fixed" not in css[css.index(".ds-global-frame"):css.index("/* ── 유틸")]


def test_backtester_keeps_its_separate_sidebar_and_collection_mobile_nav():
    source = _read(BACKTESTER / "components" / "layout" / "BacktesterShell.tsx")

    assert 'className="ds-sidebar ds-backtester-sidebar"' in source
    assert 'className="ds-backtester-mobile-nav ds-m-nav"' in source
    # BT-01: 셸과 모바일은 전략 편집기를 포함한 여섯 항목을 함께 탐색한다.
    navigation = source[source.index("const NAV_ITEMS = [") : source.index("] as const;")]
    assert navigation.count("href:") == 6
    assert 'href: "/backtest"' in navigation
    assert 'href: "/strategies", label: "전략 편집기"' in navigation
    assert 'href: "/markets/candle-store"' in navigation
    assert 'href: "/collection-targets"' in navigation
    assert 'href: "/provider-bad-rows"' in navigation
    assert 'href: "/markets/candle-reimport", label: "이력 다시 적재"' in navigation
    assert source.count("NAV_ITEMS.map") == 2
    mobile = source[source.index('<nav className="ds-backtester-mobile-nav') : source.index("</nav>")]
    assert "NAV_ITEMS.map" in mobile
    assert "ds-backtester-mobile-nav-item ds-m-nav-item" in mobile
    # BT-UI-04: 390px 모바일 뷰포트에서 6탭이 잘리지 않도록 CSS 그리드(minmax(0, 1fr))와 가로 스크롤·활성 탭 보정 계약을 지킨다.
    globals_css = _read(BACKTESTER / "app" / "globals.css")
    mobile_css = globals_css[globals_css.index(".ds-backtester-shell .ds-backtester-mobile-nav {") :]
    assert "grid-template-columns: repeat(6, minmax(0, 1fr));" in mobile_css
    assert "overflow-x: auto;" in mobile_css
    assert 'scrollIntoView({ inline: "nearest", block: "nearest" })' in source


def test_remaining_operator_panels_and_clients_keep_tokens_out_of_storage():
    for panel, client in (
        ("components/markets/CandleIngestionPanel.tsx", "lib/api/n7s9-lrh.ts"),
        ("components/markets/CollectionTargetsPanel.tsx", "lib/api/collection-targets.ts"),
    ):
        panel_source = _read(BACKTESTER / panel)
        assert 'type="password"' in panel_source
        assert 'autoComplete="off"' in panel_source
        for source in (panel_source, _read(BACKTESTER / client)):
            for forbidden in ("localStorage.setItem", "sessionStorage.setItem", "localStorage.getItem", "sessionStorage.getItem"):
                assert forbidden not in source
