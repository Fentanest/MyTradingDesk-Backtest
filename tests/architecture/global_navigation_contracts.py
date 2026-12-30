"""Candle backtester unified workbench shell and session boundary contracts."""

import re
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

    assert "ds-global-frame" in shell and "ds-global-content" in shell
    assert ".ds-global-frame" in css and ".ds-global-content" in css
    assert "position: fixed" not in css[css.index(".ds-global-frame"):css.index("/* ── 유틸")]


def test_backtester_keeps_unified_sidebar_strategy_tree_without_wts_links():
    source = _read(BACKTESTER / "components" / "layout" / "BacktesterShell.tsx")
    shell_css = _read(BACKTESTER / "components" / "layout" / "shell-redesign.css")

    assert 'className={`ds-sidebar ds-backtester-sidebar' in source
    assert 'className="ds-backtester-mobile-nav ds-m-nav"' in source
    assert 'import "./shell-redesign.css";' in source

    # Unified single workbench sidebar with collapsible toggle and strategy tree.
    assert "const SIDEBAR_GROUPS = [" in source
    assert '"만들고 검증하기"' in source
    assert '"데이터"' in source
    for href, label in (
        ("/backtest", "백테스트 · 전략"),
        ("/collection-targets", "내 수집 종목"),
        ("/markets/candle-store", "데이터 상태"),
    ):
        assert f'href: "{href}"' in source
        assert f'label: "{label}"' in source

    # Product separation: zero cross-links to WTS in BacktesterShell.
    for forbidden in (
        "실매매 화면으로 ↗",
        "실매매 화면으로 이동",
        "resolveBacktesterWtsUrl",
        "wtsUrl",
        "AUX_LINK",
        "ExternalLink",
    ):
        assert forbidden not in source, forbidden

    assert "mr-shell-collapse-btn" in source
    assert "mr-strategy-tree" in source
    assert "새 전략 / 템플릿" in source
    assert "기본 템플릿" in source
    assert 'from "@/generated/frontend-shared/ui/icons"' in source
    assert "lucide-react" not in source

    # Top bar shows the page title once.
    topbar = source[source.index('<header className="ds-topbar'):source.index("</header>")]
    assert "ds-topbar-title" in topbar
    assert "ds-backtester-mobile-wts" not in topbar

    # Calm neutral badge: ③ old_unhandled_count only, hidden at zero.
    assert "ds-badge--warning" not in source
    assert "ds-badge--muted" in source
    assert "formatMobileBadgeCount" in source
    assert "getBadRowSummary" in source
    assert "old_unhandled_count" in source

    # Footer inside main as static inline caption.
    assert '<footer className="mr-shell-disclaimer ds-backtester-footer--inline">' in source
    assert source.index('<main className="ds-backtester-main">') < source.index('<footer className="mr-shell-disclaimer')
    assert '<footer className="ds-backtester-footer">' not in source

    # Mobile bottom nav: 4 tabs (전략, 백테스트, 종목, 데이터).
    mobile_const = source[source.index("const MOBILE_NAV_ITEMS = ["):source.index("] as const;", source.index("const MOBILE_NAV_ITEMS = ["))]
    assert mobile_const.count("href:") == 4
    for href, label in (
        ("/backtest?tab=design", "전략"),
        ("/backtest?tab=results", "백테스트"),
        ("/collection-targets", "종목"),
        ("/markets/candle-store", "데이터"),
    ):
        assert f'href: "{href}"' in mobile_const
        assert f'label: "{label}"' in mobile_const
    assert "grid-template-columns: repeat(4, minmax(0, 1fr));" in shell_css
    assert ".ds-backtester-shell .ds-backtester-mobile-nav" in shell_css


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
