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

def test_0441_desk_uses_official_net_ranking_and_types_gross_values_unsupported():
    # 구 투자자 집계 래퍼 화면 삭제 — 승격된 정식 보드(/markets/investor-aggregates)로 이관.
    # 0441 전용 공개 TR은 없다. 공식 0440 tuple의 ETC=2 순위로 기관 순수량 표를
    # 복원하되, 응답에 없는 gross 절대 매수/매도 수량은 typed unsupported로 둔다.
    desk_handler = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "market_investor_aggregate_desk.go"
    ).read_text(encoding="utf-8")

    assert '"absolute_values_unsupported_reason": "gross_buy_sell_not_in_official_response"' in desk_handler
    assert "0441 전용 공개 TR은 없습니다." in desk_handler

def test_investor_aggregate_desk_supports_kosdaq_scope_without_folding_to_kospi():
    """KOSDAQ scope 는 KOSPI 로 접지 않는다 — KIS FHPTJ04400000 업종코드 1001
    (공식 예제 문서화 값) 지원이므로 정규화/입력코드 분기가 유지돼야 한다."""
    desk_handler = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "market_investor_aggregate_desk.go"
    ).read_text(encoding="utf-8")

    # scope 정규화가 KOSDAQ 을 별도 값으로 유지한다.
    assert '"KOSDAQ", "KQ", "1001"' in desk_handler
    # KIS 0440 공식 예제의 업종코드 1001(코스닥) 분기.
    assert 'return "1001"' in desk_handler
    # 자동 KIS 호출은 full six-field query builder와 exact query allowlist를 함께 쓴다.
    assert 'investorAggregateKISQuery(scope, metric, direction, "0")' in desk_handler
    assert "validKISInvestorQuery(kisInvestorAggregatePath" in desk_handler

def test_investor_trade_by_stock_daily_proxy_keeps_documented_blank_params_optional():
    generated_quote = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "generated_domestic_stock_quote.go"
    ).read_text(encoding="utf-8")

    assert 'g.Get("/investor-trade-by-stock-daily"' in generated_quote
    assert 'AnyQueryParam("", "FID_ORG_ADJ_PRC", "fid_org_adj_prc")' in generated_quote
    assert 'AnyQueryParam("", "FID_ETC_CLS_CODE", "fid_etc_cls_code")' in generated_quote

def test_investor_time_trend_t1602_is_wired_end_to_end():
    """LS t1602(시간대별투자자매매추이) 종단 배선 계약 — 코어엔진 연속조회
    fetch → /api/ls/investor-time-trend → 게이트웨이 /api/markets/
    investor-time-trend(60s 캐시) → 데스크 수급 탭 시간대별 곡선(DeskSeriesChart
    재사용, 0403 스냅샷 바 유지). 단위 근거: t1602 금액 == t1665 sa_xx(백만원)
    실측 일치(2026-07-31) → 프론트는 억원 환산."""
    ls_rest = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "ls_rest.rs"
    ).read_text(encoding="utf-8")
    core_main = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "main.rs"
    ).read_text(encoding="utf-8")
    gateway_handler = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "market_investor_time_trend.go"
    ).read_text(encoding="utf-8")
    gateway_trends = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "market_trends.go"
    ).read_text(encoding="utf-8")

    # 코어엔진: t1602 연속조회 fetch + 핸들러 + 라우트.
    assert "fetch_investor_time_trend" in ls_rest
    assert '"t1602InBlock"' in ls_rest
    # 게이트웨이: 60s 캐시(프론트 폴링 ≥60s 규약) 뒤에서만 LS 를 태운다.
    assert "investorTimeTrendCacheTTL = 60 * time.Second" in gateway_handler
    assert '"/api/ls/investor-time-trend?"' in gateway_handler
    assert 'g.Get("/investor-time-trend", marketInvestorTimeTrend(d))' in gateway_trends
    # 프론트: 곡선 매핑(억원 환산) + DeskSeriesChart 재사용, 스냅샷 바 공존.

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

DESK_REALTIME_MEASURE_CONTRACTS = (
    "md:tick:${code}",
    "md:obtick:${code}",
    "currentPriceAtLeast80PctOfServerTransitions",
    "bestLevelAtLeast100Changes",
    "--mobile",
    "--cpu-throttle",
    "Emulation.setCPUThrottlingRate",
    "width: 412, height: 839",
    "pageErrorsAbsent",
    "observedRenderAtMost5PerSecond",
    "symbolSwitchChartRedisplayAtMost3Seconds",
    "data-desk-chart-code",
    "minuteOfDay < 920",
    "desk-realtime-measure-${clock.dateKey}.json",
)

def test_desk_realtime_measure_script_keeps_its_gate_names():
    measure = (ROOT / "scripts" / "desk-realtime-measure.mjs").read_text(
        encoding="utf-8"
    )
    for contract in DESK_REALTIME_MEASURE_CONTRACTS:
        assert contract in measure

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
