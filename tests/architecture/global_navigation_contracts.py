"""Candle backtester shell layout and operator-panel session boundary contracts.

The WTS shared navigation rail/registry was removed (no runtime consumer in the
candle project); only the shell's own layout frame and the operator panel's
storage boundary remain checked here. Wave 3 removes manual operator-token
inputs and uses the same-origin HttpOnly ops session instead.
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
    shell_css = _read(BACKTESTER / "components" / "layout" / "shell-redesign.css")

    assert 'className="ds-sidebar ds-backtester-sidebar"' in source
    assert 'className="ds-backtester-mobile-nav ds-m-nav"' in source
    assert 'import "./shell-redesign.css";' in source

    # 2 semantic groups with unique icons from the shared icon boundary.
    assert "const SIDEBAR_GROUPS = [" in source
    assert '"전략 · 시뮬레이션"' in source
    assert '"시세 데이터"' in source
    for href, label in (
        ("/backtest", "백테스트"),
        ("/strategies", "전략 만들기"),
        ("/markets/candle-store", "데이터 현황"),
        ("/collection-targets", "수집 종목 설정"),
        ("/provider-bad-rows", "오류·누락 봉 점검"),
    ):
        assert f'href: "{href}"' in source
        assert f'label: "{label}"' in source
    assert "const AUX_NAV_ITEMS = [" in source
    assert 'href: "/markets/candle-reimport"' in source
    assert 'label: "고급 데이터 정비"' in source
    assert 'from "@/generated/frontend-shared/ui/icons"' in source
    assert "lucide-react" not in source
    nav_slice = source[source.index("const SIDEBAR_GROUPS = ["):source.index("const MOBILE_NAV_ITEMS = [")]
    icons = [line.split("icon:")[1].strip().rstrip(" },") for line in nav_slice.splitlines() if "icon:" in line]
    assert len(icons) == 6
    assert len(set(icons)) == 6

    # Calm warning badge: muted neutral count instead of persistent warning color.
    assert "ds-badge--warning" not in source
    assert "ds-badge--muted" in source
    assert "formatMobileBadgeCount" in source

    # Footer moved inside main as a static inline caption.
    assert '<footer className="mr-shell-disclaimer ds-backtester-footer--inline">' in source
    assert source.index('<main className="ds-backtester-main">') < source.index('<footer className="mr-shell-disclaimer')
    assert '<footer className="ds-backtester-footer">' not in source

    # Mobile bottom navigation is the core 4-tab set, one line per label.
    mobile_const = source[source.index("const MOBILE_NAV_ITEMS = ["):source.index("] as const;", source.index("const MOBILE_NAV_ITEMS = ["))]
    assert mobile_const.count("href:") == 4
    for href, label in (
        ("/backtest", "백테스트"),
        ("/strategies", "전략"),
        ("/markets/candle-store", "데이터"),
        ("/provider-bad-rows", "오류 봉"),
    ):
        assert f'href: "{href}"' in mobile_const
        assert f'label: "{label}"' in mobile_const
    assert "MOBILE_NAV_ITEMS.map" in source
    mobile = source[source.index('<nav className="ds-backtester-mobile-nav') : source.index("</nav>")]
    assert "ds-backtester-mobile-nav-item ds-m-nav-item" in mobile
    assert 'scrollIntoView({ inline: "nearest", block: "nearest" })' in source
    assert "grid-template-columns: repeat(4, minmax(0, 1fr));" in shell_css
    assert ".ds-backtester-shell .ds-backtester-mobile-nav" in shell_css
    assert "white-space: nowrap" in shell_css
    assert "overflow-x: auto;" in shell_css


def test_remaining_operator_panels_and_clients_keep_tokens_out_of_storage():
    panels = (
        "components/markets/CandleIngestionPanel.tsx",
        "components/markets/CollectionTargetsPanel.tsx",
        "components/markets/CandleReimportPanel.tsx",
        "components/markets/ProviderBadRowsPanel.tsx",
    )
    clients = (
        "lib/api/ops-session.ts",
        "lib/api/n7s9-lrh.ts",
        "lib/api/collection-targets.ts",
        "lib/api/candle-reimport.ts",
        "lib/api/provider-bad-rows.ts",
        "lib/api/system-status.ts",
        "lib/api/manual-ingestion.ts",
        "lib/api/symbols.ts",
    )
    forbidden_storage = (
        "localStorage.setItem",
        "sessionStorage.setItem",
        "localStorage.getItem",
        "sessionStorage.getItem",
    )
    for panel in panels:
        panel_source = _read(BACKTESTER / panel)
        assert 'type="password"' not in panel_source, panel
        assert "운영자 토큰" not in panel_source, panel
        assert "ensureOpsSession" in panel_source, panel
        for forbidden in forbidden_storage:
            assert forbidden not in panel_source, f"{panel}: {forbidden}"
    for client in clients:
        client_source = _read(BACKTESTER / client)
        for forbidden in forbidden_storage:
            assert forbidden not in client_source, f"{client}: {forbidden}"
