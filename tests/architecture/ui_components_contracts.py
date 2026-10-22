"""Repository layout contracts for split UI/backend regression surfaces.

P4b conclusion: LEAN's GatewayClient is now control-plane only, so the former
broker-history payload/response support tree is retired. The historical-store
provider contract and explicit absence tests replace it; keeping the old fixture
inventory was rejected because it would describe entrypoints production removed.

N13 conclusion: DeskResizable keeps the former maxHeight contract by default,
while the order-book-only contentMinimum path separates preferred and applied
height. Pinning the old JSX shorthand was rejected because it would hide that
opt-in ownership boundary instead of checking it.
"""

from __future__ import annotations

import re
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]

def test_backtester_kis_mcp_regressions_are_split_by_tool_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_kis_mcp_tools.py").exists()
    assert (tests_dir / "kis_mcp_job_store_dir_support.py").is_file()
    assert (tests_dir / "kis_mcp_job_store_build_support.py").is_file()
    assert (tests_dir / "kis_mcp_job_store_patch_support.py").is_file()
    assert (tests_dir / "kis_mcp_test_support.py").is_file()
    assert not (tests_dir / "test_kis_mcp_parameter_grid.py").exists()
    assert (tests_dir / "kis_mcp_parameter_grid_payload_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_grid_search_call_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_random_search_call_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_grid_call_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_grid_order_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_random_seed_support.py").is_file()
    assert (tests_dir / "kis_mcp_parameter_grid_test_support.py").is_file()
    assert (tests_dir / "test_kis_mcp_parameter_grid_order.py").is_file()
    assert (tests_dir / "test_kis_mcp_parameter_random_seed.py").is_file()
    assert not (tests_dir / "test_kis_mcp_optimize_job_store.py").exists()
    assert (tests_dir / "kis_mcp_optimize_preset_support.py").is_file()
    assert (tests_dir / "kis_mcp_optimize_runtime_support.py").is_file()
    assert (tests_dir / "kis_mcp_optimize_call_support.py").is_file()
    assert (tests_dir / "kis_mcp_optimize_schedule_support.py").is_file()
    assert (tests_dir / "kis_mcp_optimize_test_support.py").is_file()
    assert (tests_dir / "test_kis_mcp_optimize_combinations.py").is_file()
    assert (tests_dir / "test_kis_mcp_optimize_pending_progress.py").is_file()
    assert not (tests_dir / "test_kis_mcp_report_json.py").exists()
    assert (tests_dir / "kis_mcp_report_job_support.py").is_file()
    assert (tests_dir / "kis_mcp_report_result_support.py").is_file()
    assert (tests_dir / "kis_mcp_report_call_support.py").is_file()
    assert (tests_dir / "kis_mcp_report_test_support.py").is_file()
    assert (tests_dir / "test_kis_mcp_report_summary.py").is_file()
    assert (tests_dir / "test_kis_mcp_report_metrics.py").is_file()
    assert not (tests_dir / "test_kis_mcp_strategy_runtime.py").exists()
    assert (tests_dir / "kis_mcp_strategy_presets_support.py").is_file()
    assert (tests_dir / "kis_mcp_strategy_yaml_render_support.py").is_file()
    assert (tests_dir / "kis_mcp_strategy_runtime_test_support.py").is_file()
    assert (tests_dir / "test_kis_mcp_strategy_presets.py").is_file()
    assert (tests_dir / "test_kis_mcp_strategy_yaml_overrides.py").is_file()

def test_backtester_strategy_schema_regressions_are_split_by_validation_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert (tests_dir / "strategy_schema_alias_payload_support.py").is_file()
    assert (tests_dir / "strategy_schema_validate_call_support.py").is_file()
    assert (tests_dir / "strategy_schema_alias_test_support.py").is_file()
    assert (tests_dir / "test_indicator_aliases.py").is_file()

def test_backtester_job_store_regressions_are_split_by_state_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_job_store.py").exists()
    assert not (tests_dir / "test_job_store_lifecycle.py").exists()
    assert (tests_dir / "job_store_test_support.py").is_file()
    assert (tests_dir / "job_store_memory_builder_support.py").is_file()
    assert (tests_dir / "job_store_persisted_builder_support.py").is_file()
    assert (tests_dir / "job_store_builder_support.py").is_file()
    assert (tests_dir / "job_store_create_update_support.py").is_file()
    assert (tests_dir / "job_store_completion_list_support.py").is_file()
    assert (tests_dir / "job_store_delete_support.py").is_file()
    assert (tests_dir / "job_store_state_test_support.py").is_file()
    assert (tests_dir / "job_store_completed_persistence_support.py").is_file()
    assert (tests_dir / "job_store_reload_recovery_support.py").is_file()
    assert (tests_dir / "job_store_persistence_test_support.py").is_file()
    assert (tests_dir / "test_job_store_create_update.py").is_file()
    assert (tests_dir / "test_job_store_completion_list.py").is_file()
    assert (tests_dir / "test_job_store_delete.py").is_file()
    assert (tests_dir / "test_job_store_persistence.py").is_file()
    assert (tests_dir / "test_job_store_reload_recovery.py").is_file()

def test_backtester_gateway_client_has_no_historical_contract_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_gateway_client.py").exists()
    retired_support = {
        "gateway_client_payload_support.py",
        "gateway_client_response_support.py",
        "gateway_client_test_support.py",
        "gateway_client_parse_call_support.py",
        "gateway_client_decode_test_support.py",
        "gateway_client_request_patch_support.py",
        "gateway_client_request_call_support.py",
        "gateway_client_request_test_support.py",
    }
    assert all(not (tests_dir / name).exists() for name in retired_support)
    assert (tests_dir / "test_historical_store_provider.py").is_file()
    for name in (
        "test_gateway_client_request_target.py",
        "test_gateway_client_request_headers.py",
        "test_gateway_client_daily_decode.py",
        "test_gateway_client_intraday_pagination.py",
    ):
        assert (tests_dir / name).is_file()


def test_shared_design_tokens_document_the_only_responsive_breakpoints():
    open_api = ROOT / "apps" / "open-trading-api"
    source = (open_api / "frontend-shared" / "src" / "design" / "tokens.css").read_text(
        encoding="utf-8"
    )

    for contract in (
        "1180px — 좁은 데스크톱 레이아웃 예외",
        "900px — 모바일 주 분기",
        "600px — 모바일 밀도 분기",
        "새 경계값을 발명하지 말고",
    ):
        assert contract in source

    for frontend in ("backtester/frontend",):
        generated = (
            open_api
            / frontend
            / "src"
            / "generated"
            / "frontend-shared"
            / "design"
            / "tokens.css"
        ).read_text(encoding="utf-8")
        assert generated == source

def test_frontends_use_the_shared_icon_boundary():
    open_api = ROOT / "apps" / "open-trading-api"
    shared = open_api / "frontend-shared" / "src" / "ui" / "icons.tsx"
    source = shared.read_text(encoding="utf-8")

    assert "size = ICON_SIZES.md" in source
    assert "strokeWidth = 1.75" in source
    assert 'from "lucide-react"' in source

    for frontend in ("backtester/frontend",):
        app_source = open_api / frontend / "src"
        generated = app_source / "generated" / "frontend-shared" / "ui" / "icons.tsx"
        assert generated.read_text(encoding="utf-8") == source

        offenders = []
        for path in app_source.rglob("*.tsx"):
            if "generated" in path.relative_to(app_source).parts:
                continue
            if 'from "lucide-react"' in path.read_text(encoding="utf-8"):
                offenders.append(path.relative_to(app_source).as_posix())
        assert offenders == []

def test_frontend_hex_colors_live_in_shared_design_tokens():
    open_api = ROOT / "apps" / "open-trading-api"
    hex_color = re.compile(r"#[0-9A-Fa-f]{3}(?:[0-9A-Fa-f]{3})?\b")

    offenders = []
    for frontend in ("backtester/frontend",):
        app_source = open_api / frontend / "src"
        for suffix in ("*.ts", "*.tsx", "*.css"):
            for path in app_source.rglob(suffix):
                if "generated" in path.relative_to(app_source).parts:
                    continue
                if hex_color.search(path.read_text(encoding="utf-8")):
                    offenders.append(path.relative_to(open_api).as_posix())

    assert offenders == []

def test_global_nav_rail_keeps_the_navigate_after_pop_hook():
    nav = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "frontend-shared"
        / "src"
        / "nav"
        / "GlobalNavRail.tsx"
    ).read_text(encoding="utf-8")

    assert "if (onNavigate) onNavigate(navigate)" in nav
    assert "window.location.assign(href)" in nav
    assert "onNavigate?: (navigate: () => void) => void" in nav

def test_strategy_builder_tree_is_removed_and_candle_backtester_is_the_only_ui():
    # BT-P3: the unreleased strategy-builder UI (user decision 9) is deleted.
    # This single absence check replaces the per-route/per-file absence checks
    # that targeted paths inside that tree (retired routes, deleted order
    # surfaces, preview mocks, legacy desk layers, wiki, eslint output).
    open_api = ROOT / "apps" / "open-trading-api"
    assert not (open_api / "strategy_builder").exists()
    assert (open_api / "backtester" / "frontend" / "package.json").is_file()

def test_browser_only_audit_items_now_use_workspace_volume_endpoints():
    gateway_main = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "main.go"
    ).read_text(encoding="utf-8")
    workspace_handler = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "workspace_state.go"
    ).read_text(encoding="utf-8")
    backtester_stock_input = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "components"
        / "symbols"
        / "StockInput.tsx"
    ).read_text(encoding="utf-8")
    assert "RegisterWorkspaceState(api.Group(\"/workspace\"), deps)" in gateway_main
    assert "/strategy-builder/custom-strategies" in workspace_handler
    assert "/strategy-builder/execute-stocks" in workspace_handler
    assert "/backtester/stocks" in workspace_handler
    assert "strategy-builder/custom-strategies" in workspace_handler
    assert "strategy-builder/execute-stocks" in workspace_handler
    assert "backtester/stocks" in workspace_handler
    assert "listBacktesterWorkspaceStocks" in backtester_stock_input
    assert "syncBacktesterWorkspaceStocks" in backtester_stock_input

def test_m3_mobile_satellites_and_backtester_share_responsive_contracts():
    open_api = ROOT / "apps" / "open-trading-api"
    backtester = open_api / "backtester" / "frontend" / "src"

    shared_css = (open_api / "frontend-shared" / "src" / "design" / "primitives.css").read_text(
        encoding="utf-8"
    )
    shared_breakpoints = {
        int(value)
        for value in re.findall(r"@media \(max-width: (\d+)px\)", shared_css)
    }
    assert shared_breakpoints == {600, 900}
    assert ".ds-m-nav" in shared_css
    assert ".ds-m-nav-item" in shared_css
    assert ".ds-m-sheet-layer" in shared_css
    assert ".ds-m-sheet-backdrop" in shared_css
    assert ".ds-m-sheet" in shared_css
    assert ".ds-m-cta" in shared_css
    assert "min-height: var(--ds-mobile-nav-h)" in shared_css
    assert "min-height: var(--ds-mobile-cta-h)" in shared_css

    backtester_css = (backtester / "app" / "globals.css").read_text(encoding="utf-8")
    for breakpoint in (1180, 900, 600):
        assert f"@media (max-width: {breakpoint}px)" in backtester_css
    for legacy_breakpoint in (960, 720, 480):
        assert f"@media (max-width: {legacy_breakpoint}px)" not in backtester_css
    shell = (
        backtester / "components" / "layout" / "BacktesterShell.tsx"
    ).read_text(encoding="utf-8")
    # SPLIT-P5G: BacktesterShell은 존재하며 캔들 프로젝트의 두 화면만 탐색한다.
    navigation = shell.split("const NAV_ITEMS = [", 1)[1].split("] as const", 1)[0]
    assert navigation.count("href:") == 2
    assert 'href: "/backtest"' in navigation
    assert 'href: "/markets/candle-store"' in navigation
    assert 'aria-current={active ? "page" : undefined}' in shell
    assert 'gridTemplateColumns: "repeat(2, minmax(0, 1fr))"' in shell
    assert "/trading" not in shell
    assert "GlobalNavFrame" not in shell
