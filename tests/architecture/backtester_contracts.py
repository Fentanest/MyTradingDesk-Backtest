from __future__ import annotations

from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]


def test_backtest_gateway_stays_lean_backed():
    source = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "api-gateway-go"
        / "handlers"
        / "backtest.go"
    ).read_text(encoding="utf-8")

    # 듀얼 엔진 라우팅 도입으로 주석 표기가 "Lean-backed" → "LEAN-backed"로 변경됨 (backtest.go:19)
    assert "LEAN-backed backtester" in source
    # /run 은 스테이지 전략만 Rust로 보내고 단순 전략은 여전히 LEAN 폴백한다.
    # 백테스트는 시장데이터 소비자이므로 KIS 토큰을 발급·주입하지 않는다.
    assert 'return proxyToLean(c, d, fiber.MethodPost, "/api/backtest/run")' in source
    assert "forwardLeanJSONWithAuth" not in source
    # /jobs 단일 LEAN 프록시는 Rust+LEAN 병합(mergeBacktestJobs)으로 이동, LEAN 업스트림은 병합 목록에 유지 (backtest.go:30,143)
    assert "return mergeBacktestJobs(c, d)" in source
    assert "d.RustEngine, d.LeanBacktest" in source
    # per-job 라우팅은 알 수 없는 job id를 LEAN으로 기본 라우팅해 LEAN 이력 호환 유지 (backtest.go:51)
    assert "return proxyToLean(c, d, method, path)" in source


def test_historical_rejects_live_only_graphs():
    core = ROOT / "apps" / "open-trading-api" / "core-engine-rust" / "src"
    backtest = (core / "backtest_api.rs").read_text(encoding="utf-8")
    model = (core / "graph_runtime" / "model.rs").read_text(encoding="utf-8")

    historical = (core / "backtester" / "historical.rs").read_text(encoding="utf-8")
    assert "live_only_entry_triggers(plan)" in historical
    assert "backtester::historical_unsupported_reason" in backtest
    assert "HISTORICAL_EVENT_UNSUPPORTED" in historical
    for trigger in ("quote_tick", "order_fill", "position_closed"):
        assert f'"{trigger}"' in model




def test_backtester_trade_markers_align_to_equity_curve_keys():
    source = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "app"
        / "backtest"
        / "page.tsx"
    ).read_text(encoding="utf-8")

    assert "normalizeTradeMarkerDate(" in source
    assert "isDailyBacktestInterval(" in source
    assert "parseBacktestDateKey(" in source
    assert "sameDayPoints.length > 0 ? sameDayPoints : datedPoints" in source
    assert 'date: normalizeTradeMarkerDate(trade.time, result.interval, chartData)' in source




def test_backtester_lean_service_regressions_are_split_by_service_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_lean_service.py").exists()
    assert not (tests_dir / "test_lean_service_helper_contracts.py").exists()
    assert not (tests_dir / "test_lean_service_symbol_properties.py").exists()
    assert (tests_dir / "lean_service_symbol_properties_rewrite_support.py").is_file()
    assert (tests_dir / "lean_service_symbol_properties_parse_support.py").is_file()
    assert (tests_dir / "lean_service_symbol_properties_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_symbol_properties_rewrite.py").is_file()
    assert (tests_dir / "test_lean_service_symbol_properties_parse.py").is_file()
    assert (tests_dir / "lean_service_runtime_layout_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_runtime_support_layout.py").is_file()
    assert not (tests_dir / "test_lean_service_market_helpers.py").exists()
    assert (tests_dir / "lean_service_resample_bars_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_resample_bars.py").is_file()
    assert (tests_dir / "lean_service_market_detect_support.py").is_file()
    assert (tests_dir / "lean_service_interval_count_support.py").is_file()
    assert (tests_dir / "lean_service_market_interval_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_market_interval_helpers.py").is_file()
    assert not (tests_dir / "test_lean_service_backtest_runs.py").exists()
    assert not (tests_dir / "lean_service_backtest_test_support.py").exists()
    assert (tests_dir / "lean_service_backtest_strategy_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_domestic_market_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_us_market_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_market_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_strategy_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_domestic_daily_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_domestic_intraday_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_domestic_index_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_domestic_market_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_us_market_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_market_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_gateway_fixture_support.py").is_file()
    assert (tests_dir / "lean_service_benchmark_gateway_support.py").is_file()
    assert not (tests_dir / "lean_service_backtest_result_support.py").exists()
    assert (tests_dir / "lean_service_backtest_result_writer.py").is_file()
    assert not (tests_dir / "lean_service_backtest_daily_payload_support.py").exists()
    assert (tests_dir / "lean_service_backtest_daily_statistics_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_daily_charts_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_daily_orders_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_daily_charts_orders_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_daily_result_support.py").is_file()
    assert not (tests_dir / "lean_service_backtest_intraday_payload_support.py").exists()
    assert (tests_dir / "lean_service_backtest_intraday_statistics_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_intraday_charts_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_intraday_orders_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_intraday_charts_orders_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_intraday_result_support.py").is_file()
    assert not (tests_dir / "test_lean_service_backtest_daily_submit.py").exists()
    assert not (tests_dir / "test_lean_service_backtest_daily_result.py").exists()
    assert not (tests_dir / "lean_service_perform_backtest_support.py").exists()
    assert (tests_dir / "lean_service_service_builder_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_harness_support.py").is_file()
    assert (tests_dir / "lean_service_ready_bypass_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_daily_run_patch_support.py").is_file()
    assert (tests_dir / "lean_service_backtest_completion_support.py").is_file()
    assert not (tests_dir / "lean_service_backtest_request_support.py").exists()
    assert (tests_dir / "lean_service_domestic_request_support.py").is_file()
    assert (tests_dir / "lean_service_us_request_support.py").is_file()
    assert (tests_dir / "test_lean_service_daily_metrics.py").is_file()
    assert not (tests_dir / "test_lean_service_daily_curves.py").exists()
    assert (tests_dir / "lean_service_daily_curve_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_daily_benchmark_curve.py").is_file()
    assert (tests_dir / "test_lean_service_daily_portfolio_curves.py").is_file()
    assert not (tests_dir / "test_lean_service_submit_completion.py").exists()
    assert (tests_dir / "lean_service_submit_test_support.py").is_file()
    assert (tests_dir / "lean_service_submit_request_support.py").is_file()
    assert (tests_dir / "lean_service_submit_patch_support.py").is_file()
    assert (tests_dir / "lean_service_submit_wait_support.py").is_file()
    assert (tests_dir / "lean_service_submit_completion_support.py").is_file()
    assert (tests_dir / "test_lean_service_submit_status.py").is_file()
    assert (tests_dir / "test_lean_service_submit_result.py").is_file()
    assert not (tests_dir / "test_lean_service_backtest_intraday_us.py").exists()
    assert not (tests_dir / "test_lean_service_backtest_intraday_custom_yaml.py").exists()
    assert (tests_dir / "lean_service_intraday_backtest_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_request_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_run_patch_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_completion_support.py").is_file()
    assert (tests_dir / "test_lean_service_intraday_summary.py").is_file()
    assert not (tests_dir / "test_lean_service_intraday_curves.py").exists()
    assert (tests_dir / "lean_service_perform_backtest_call_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_curve_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_intraday_symbol_curve.py").is_file()
    assert (tests_dir / "test_lean_service_intraday_equity_curve.py").is_file()
    assert not (tests_dir / "test_lean_service_backtest_us_daily.py").exists()
    assert (tests_dir / "test_lean_service_us_daily_interval.py").is_file()
    assert (tests_dir / "test_lean_service_us_daily_trades.py").is_file()
    assert not (tests_dir / "test_lean_service_backtest_benchmark_guardrails.py").exists()
    assert not (tests_dir / "lean_service_benchmark_guardrails_test_support.py").exists()
    assert (tests_dir / "lean_service_benchmark_service_support.py").is_file()
    assert (tests_dir / "lean_service_benchmark_job_support.py").is_file()
    assert (tests_dir / "lean_service_benchmark_run_support.py").is_file()
    assert (tests_dir / "lean_service_benchmark_completion_support.py").is_file()
    assert (tests_dir / "test_lean_service_benchmark_curve_skip.py").is_file()
    assert (tests_dir / "test_lean_service_benchmark_skip_log.py").is_file()
    assert not (tests_dir / "test_lean_service_runtime_ready.py").exists()
    assert (tests_dir / "lean_service_ready_service_support.py").is_file()
    assert (tests_dir / "lean_service_ready_job_support.py").is_file()
    assert (tests_dir / "lean_service_ready_test_support.py").is_file()
    assert (tests_dir / "lean_service_ready_pull_order_support.py").is_file()
    assert (tests_dir / "lean_service_ready_status_log_support.py").is_file()
    assert (tests_dir / "lean_service_ready_success_support.py").is_file()
    assert (tests_dir / "lean_service_ready_failure_support.py").is_file()
    assert (tests_dir / "lean_service_ready_call_support.py").is_file()
    assert (tests_dir / "test_lean_service_image_pull_order.py").is_file()
    assert (tests_dir / "test_lean_service_image_ready_log.py").is_file()
    assert (tests_dir / "test_lean_service_docker_ready_failures.py").is_file()
    assert not (tests_dir / "test_lean_service_cache_and_results.py").exists()
    assert not (tests_dir / "test_lean_service_benchmark_and_trades.py").exists()
    assert (tests_dir / "lean_service_benchmark_curve_seed_support.py").is_file()
    assert (tests_dir / "lean_service_benchmark_curve_test_support.py").is_file()
    assert (tests_dir / "test_lean_service_benchmark_curve.py").is_file()
    assert not (tests_dir / "test_lean_service_trades_decode.py").exists()
    assert (tests_dir / "lean_service_trades_service_support.py").is_file()
    assert (tests_dir / "lean_service_trades_order_result_support.py").is_file()
    assert (tests_dir / "lean_service_trades_test_support.py").is_file()
    assert (tests_dir / "lean_service_trades_call_support.py").is_file()
    assert (tests_dir / "lean_service_trades_filtering_support.py").is_file()
    assert (tests_dir / "lean_service_trades_normalization_support.py").is_file()
    assert (tests_dir / "lean_service_trades_load_support.py").is_file()
    assert (tests_dir / "test_lean_service_trades_filtering.py").is_file()
    assert (tests_dir / "test_lean_service_trades_normalization.py").is_file()
    assert not (tests_dir / "test_lean_service_daily_cache.py").exists()
    assert (tests_dir / "lean_service_daily_cache_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_daily_cache_test_support.py").is_file()
    assert (tests_dir / "lean_service_daily_cache_seed_support.py").is_file()
    assert (tests_dir / "lean_service_daily_cache_request_support.py").is_file()
    assert (tests_dir / "lean_service_daily_cache_load_support.py").is_file()
    assert (tests_dir / "test_lean_service_daily_cache_hit.py").is_file()
    assert (tests_dir / "test_lean_service_daily_cache_slice.py").is_file()
    assert not (tests_dir / "test_lean_service_intraday_cache.py").exists()
    assert (tests_dir / "lean_service_intraday_cache_gateway_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_cache_test_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_cache_seed_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_cache_request_support.py").is_file()
    assert (tests_dir / "lean_service_intraday_cache_load_support.py").is_file()
    assert (tests_dir / "test_lean_service_intraday_cache_hit.py").is_file()
    assert (tests_dir / "test_lean_service_intraday_cache_resample.py").is_file()




def test_backtester_lean_app_regressions_are_split_by_api_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_lean_app.py").exists()
    assert not (tests_dir / "lean_app_test_support.py").exists()
    assert (tests_dir / "lean_app_health_submit_service_support.py").is_file()
    assert (tests_dir / "lean_app_job_route_service_support.py").is_file()
    assert (tests_dir / "lean_app_route_service_support.py").is_file()
    assert (tests_dir / "lean_app_pending_service_support.py").is_file()
    assert (tests_dir / "lean_app_failed_service_support.py").is_file()
    assert (tests_dir / "lean_app_missing_service_support.py").is_file()
    assert (tests_dir / "lean_app_result_service_support.py").is_file()
    assert (tests_dir / "lean_app_default_client_support.py").is_file()
    assert (tests_dir / "lean_app_client_test_support.py").is_file()
    assert (tests_dir / "lean_app_pending_client_support.py").is_file()
    assert (tests_dir / "lean_app_failed_client_support.py").is_file()
    assert (tests_dir / "lean_app_missing_client_support.py").is_file()
    assert (tests_dir / "lean_app_health_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_submit_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_health_submit_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_status_route_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_delete_route_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_job_status_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_job_result_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_job_delete_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_job_route_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_route_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_pending_result_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_failed_result_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_result_route_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_result_status_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_missing_status_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_missing_result_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_missing_delete_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_missing_job_fetch_support.py").is_file()
    assert (tests_dir / "lean_app_result_fetch_support.py").is_file()
    assert not (tests_dir / "test_lean_app_http_contract.py").exists()
    assert not (tests_dir / "test_lean_app_route_contract.py").exists()
    assert (tests_dir / "test_lean_app_health_route.py").is_file()
    assert (tests_dir / "test_lean_app_submit_route.py").is_file()
    assert (tests_dir / "test_lean_app_job_routes.py").is_file()
    assert not (tests_dir / "test_lean_app_result_edge_cases.py").exists()
    assert (tests_dir / "test_lean_app_pending_result.py").is_file()
    assert (tests_dir / "test_lean_app_failed_result.py").is_file()
    assert (tests_dir / "test_lean_app_missing_job.py").is_file()
    assert (tests_dir / "lean_app_runtime_env_seed_support.py").is_file()
    assert (tests_dir / "lean_app_build_service_env_support.py").is_file()
    assert (tests_dir / "test_lean_app_build_service_env.py").is_file()




def test_backtester_lean_executor_regressions_are_split_by_mount_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_lean_executor.py").exists()
    assert (tests_dir / "test_lean_executor_host_paths.py").is_file()
    assert not (tests_dir / "test_lean_executor_run_mounts.py").exists()
    assert (tests_dir / "lean_executor_host_path_test_support.py").is_file()
    assert (tests_dir / "lean_executor_self_mount_support.py").is_file()
    assert (tests_dir / "lean_executor_project_fixture_support.py").is_file()
    assert (tests_dir / "lean_executor_mount_path_support.py").is_file()
    assert (tests_dir / "lean_executor_run_patch_support.py").is_file()
    assert (tests_dir / "lean_executor_run_call_support.py").is_file()
    assert (tests_dir / "lean_executor_mount_test_support.py").is_file()
    assert (tests_dir / "test_lean_executor_data_mounts.py").is_file()
    assert (tests_dir / "test_lean_executor_config_mount.py").is_file()




def test_backtester_lean_codegen_regressions_are_split_by_interval_surface():
    tests_dir = ROOT / "apps" / "open-trading-api" / "backtester" / "tests"

    assert not (tests_dir / "test_lean_codegen.py").exists()
    assert (tests_dir / "lean_codegen_test_support.py").is_file()
    assert (tests_dir / "lean_codegen_generate_call_support.py").is_file()
    assert (tests_dir / "lean_codegen_render_test_support.py").is_file()
    assert (tests_dir / "test_lean_codegen_daily.py").is_file()
    assert (tests_dir / "test_lean_codegen_minute.py").is_file()




def test_backtester_equity_chart_supports_symbol_overlay_curves():
    service = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "lean_backend"
        / "service.py"
    ).read_text(encoding="utf-8")
    backtest_page = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "app"
        / "backtest"
        / "page.tsx"
    ).read_text(encoding="utf-8")
    equity_chart = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "components"
        / "backtest"
        / "EquityChart.tsx"
    ).read_text(encoding="utf-8")
    result_types = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "types"
        / "backtest.ts"
    ).read_text(encoding="utf-8")

    assert '"symbol_curves": symbol_curves' in service
    assert "def _load_symbol_curves(" in service
    assert "def _detect_intraday_curve_shift(" in service
    assert "symbol_curves?: Record<string, Record<string, number>>;" in result_types
    assert "buildSymbolCurveDataKey" in backtest_page
    assert "const symbolSeries: SymbolCurveSeries[] = useMemo(() => {" in backtest_page
    assert "symbolSeries={symbolSeries}" in backtest_page
    assert "export interface SymbolCurveSeries" in equity_chart
    assert "symbolSeries.map((series) => (" in equity_chart
    assert "<Line" in equity_chart


def test_backtester_formal_ui_uses_shared_ds_workbench_without_legacy_header():
    frontend = ROOT / "apps" / "open-trading-api" / "backtester" / "frontend"
    layout = (frontend / "src" / "app" / "layout.tsx").read_text(encoding="utf-8")
    page = (frontend / "src" / "app" / "backtest" / "page.tsx").read_text(encoding="utf-8")
    shell = (
        frontend / "src" / "components" / "layout" / "BacktesterShell.tsx"
    ).read_text(encoding="utf-8")
    chart = (
        frontend / "src" / "components" / "backtest" / "EquityChart.tsx"
    ).read_text(encoding="utf-8")

    assert '<BacktesterShell>{children}</BacktesterShell>' in layout
    assert "export const viewport: Viewport" in layout
    assert 'viewportFit: "cover"' in layout
    assert "color: VIEWPORT_THEME_COLORS.light" in layout
    assert "color: VIEWPORT_THEME_COLORS.dark" in layout
    assert 'className="ds-root ds-shell ds-backtester-shell"' in shell
    assert not (frontend / "src" / "app" / "design-preview").exists()
    assert 'className="ds-backtest-workbench"' in page
    assert 'className="ds-btn ds-btn--primary ds-backtest-run-button"' in page
    assert 'className="ds-table"' in page
    assert 'strategy: "var(--ds-primary)"' in chart
    assert not (frontend / "src" / "components" / "layout" / "Header.tsx").exists()


def test_backtester_ds_rewrite_preserves_run_resume_and_result_contracts():
    page = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "backtester"
        / "frontend"
        / "src"
        / "app"
        / "backtest"
        / "page.tsx"
    ).read_text(encoding="utf-8")

    assert "runBacktest({" in page
    assert "runCustomBacktest(" in page
    assert "writeActiveBacktestJob(response.job_id)" in page
    assert (
        'const jobId = new URL(window.location.href).searchParams.get("run") || readActiveBacktestJob()?.jobId;\n'
        '    if (!jobId) return;\n'
        '    void resolveBacktestJob(jobId, { restoring: true });'
    ) in page
    assert 'data-testid="backtest-loading-overlay"' in page
    assert 'data-testid="backtest-result-header"' in page
    assert 'id="backtest-trades"' in page
