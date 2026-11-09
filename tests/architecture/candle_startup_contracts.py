"""P5-s: fixed candle startup surface; dormant WTS modules are not registrations.

Expected inventories are literal, never derived from current source or a mode flag.
Changing an inventory requires review of the candle/backtester consumer contract.
"""
from pathlib import Path
import re

import yaml

ROOT = Path(__file__).resolve().parents[2] / "apps/open-trading-api"

def source(path):
    return (ROOT / path).read_text()

# Every removed core route, including read/control routes that can reach WTS state.
WTS_CORE_ROUTES = {
    "/internal/n18/prepare", "/internal/n18/submit", "/api/ws",
    "/api/realtime/catalog", "/api/realtime/catalog/:id", "/api/strategy/execute",
    "/api/orders/execute", "/api/orders/resolution", "/api/orders/cancel", "/api/orders/proxy",
    "/api/auto-trading/dashboard", "/api/auto-trading/research-outcomes/:run_id",
    "/api/auto-trading/jobs", "/api/auto-trading/jobs/:job_id",
    "/api/auto-trading/jobs/:job_id/start", "/api/auto-trading/jobs/:job_id/stop",
    "/api/auto-trading/jobs/:job_id/run-now", "/api/auto-trading/jobs/:job_id/stocks/:stock_code",
    "/api/auto-trading/jobs/:job_id/journal", "/api/auto-trading/jobs/:job_id/approvals/:candidate_id",
    "/api/auto-trading/jobs/:job_id/approval-policy", "/api/auto-trading/jobs/:job_id/ownership/:stock_code",
    "/api/auto-trading/kill-switch", "/api/auto-trading/settings",
}
# F3 adds the candle-only operator reimport POST/GET route; WTS inventory is unchanged.
# U28-E adds operator-authorized candle period reset; it has no WTS consumer.
# U9 reuses the proven domestic period clock for LEAN's read-only projection.
CORE_ROUTES = set("""
/health/live /health/ready /api/health /api/market-calendar /metrics
/api/strategy/parse /api/strategy/validate /api/strategy/build /api/strategy/preview
/api/backtest/run /api/backtest/jobs /api/backtest/compare /api/backtest/:job_id/status
/api/backtest/:job_id/result /api/backtest/:job_id/factsheet.pdf /api/backtest/:job_id
/api/symbols/collect /api/candles/backfill/start /api/candles/backfill/status
/api/candles/update /api/candles/update/status /api/candles/ingestion/status
/api/candles/ingestion/summary /api/candles/ingestion/requests /api/candles/ingestion/coordinates
/api/candles/ingestion/expected-coordinates /api/candles/ingestion/registrations
/internal/candles/ingestion/store-misses /internal/candles/ingestion/integrity-recollection
/internal/candles/auxiliary-visibility
/internal/candles/collectors/status /internal/candles/collectors/:action
/internal/candles/ingestion/reimport/:action
/internal/candles/ingestion/period-reset/:action
/internal/candles/ingestion/control/:action /internal/candles/ingestion/coordinate-retries
/internal/candles/ingestion/coordinate-retries/:retry_id /internal/candle-ingestion/dq/us/:symbol
/internal/candle-ingestion/dq/kr/:symbol /internal/candle-ingestion/dq/index-us/:symbol
/api/candles/history/:asset/:market/:symbol /api/candles/:code
/api/us-candles/backfill/start /api/us-candles/backfill/status /api/us-candles/update
/api/us-candles/update/status /api/us-candles/deepen /api/us-symbols/collect /api/us-symbols/nasdaq-parity
/api/investor-flow/backfill/start /api/investor-flow/backfill/status /api/investor-flow/update/start

  /api/ls/overseas/candles/:symbol
""".split())

def test_core_candle_startup_has_zero_wts_entries():
    main = source("core-engine-rust/src/main.rs")
    state = source("core-engine-rust/src/state.rs")
    routes = re.findall(r'\.route\(\s*"([^"]+)"', main)
    assert set(routes) == CORE_ROUTES
    assert len(routes) == len(CORE_ROUTES)
    assert not (set(routes) & WTS_CORE_ROUTES)
    assert re.findall(r'\.merge\(([^\n]+)', main) == [
        'us_session_authority::routes(state.data_root.clone()))',
        'collection_targets::routes(state.clone()))',
        'provider_bad_rows::routes(state.clone()))',
        'candle_trash::routes(state.clone()))',
    ]
    assert re.findall(r'\.route\(\s*"([^"]+)"', source("core-engine-rust/src/us_session_authority.rs")) == [
        "/api/overseas/session-authority"
    ]
    # PLAN-v0.3 §3.1 (BT-C1): candle-only collection-target store; no WTS consumer.
    assert re.findall(r'\.route\(\s*"([^"]+)"', source("core-engine-rust/src/collection_targets.rs")) == [
        "/api/collection-targets/:market", "/api/collection-targets/:market/progress",
        "/api/collection-targets/:market/mode",
        "/api/collection-targets/:market/symbols", "/api/collection-targets/:market/symbols/:code",
    ]
    # BT-C4: approved candle-only data/trash API; original WTS exclusions stay.
    assert re.findall(r'\.route\(\s*"([^"]+)"', source("core-engine-rust/src/candle_trash.rs")) == [
        "/api/candle-data/:market", "/api/candle-trash/:market", "/api/candle-trash/:market/restore",
    ]
    # BADROW U1: explicit metadata-only surface; no public core mutation route.
    assert re.findall(r'\.route\(\s*"([^"]+)"', source("core-engine-rust/src/provider_bad_rows/http.rs")) == [
        "/internal/candles/provider-bad-rows",
        "/internal/candles/provider-bad-rows/summary",
        "/internal/candles/provider-bad-rows/:id",
        "/internal/candles/provider-bad-rows/:id/history",
        "/internal/candles/provider-bad-rows/:id/neighbors",
        "/internal/candles/provider-bad-rows/approve",
        "/internal/candles/provider-bad-rows/revoke",
        "/internal/candles/provider-bad-rows/refetch",
        "/internal/candles/provider-bad-rows/refetch/:request_id",
    ]
    for forbidden in ("state.watch_bot", "spawn_realtime_demand_export", "run_job_loop", "ws::ws_handler"):
        assert forbidden not in main
    for forbidden in ("WatchBotManager::default(", "RealtimeHub::new(", "KisConfig::load("):
        assert forbidden not in state
    for field in ("auth", "watch_bot", "realtime_hub", "context_service_url"):
        assert not re.search(r"pub\s+" + field + r"\s*:", state)
    for module in ("kis_auth", "kis_config", "kis_issuance", "kis_rest", "kis_ws", "ws", "ws_generated", "order_api", "watch_bot", "watch_bot_api", "n18_order_guard", "n18_supervised"):
        assert not (ROOT / "core-engine-rust/src" / (module + ".rs")).exists()
        assert not re.search(r"mod\s+" + module + r";", main)
    assert "--checkpoint-workspace" not in main
    for required in ("candle_ingestion::bootstrap", "coordinate_retry::spawn_dispatcher",
                     "candle_store::spawn_daily_updater", "us_candle_store::spawn_daily_updater",
                     "investor_flow_store::spawn_daily_updater", "investor_flow_store::spawn_investor_backfill"):
        assert required in main
    assert "candle_wal::recover_startup" in state
    assert "candle_wal::recover_all" not in state
    assert "JobStore::new()" in state

def test_gateway_registers_only_fixed_candle_backtest_surface():
    main = source("api-gateway-go/main.go").split("func main() {", 1)[1].split("\nfunc gatewayCORS", 1)[0]
    assert re.findall(r'handlers\.(Register\w+)\(', main) == [
        "RegisterHealth", "RegisterMarketCalendarQuery", "RegisterStrategies",
        "RegisterFiles", "RegisterSymbols", "RegisterSymbolMasterCollections", "RegisterBacktest", "RegisterWorkspaceState",
        "RegisterCandleIngestionPublic", "RegisterCollectionTargets", "RegisterProviderBadRows", "RegisterSystem", "RegisterSystemOps",
        "RegisterCandleIngestion",
    ]
    for forbidden in (
        "ConfigureN18", "ConfigureFillStream", "ConfigurePortfolio", "NewMarketTrendRecorder",
        "NewKISInvestorRecorder", "OrderAuthority", "Membership.Start", "marketdata.New",
        "kiwoom.NewClient", "toss.NewClient", "StartBrokerReconnectScheduler", "StartPortfolioAutomation",
        "registerUnusedTRRoutes", "registerObservedUnusedTRRoutes",
    ):
        assert forbidden not in main
    # CALIMP P3 retains gateway readers; core owns the sole calendar producer.
    assert "deps.MarketCalendar = handlers.NewMarketCalendarService(deps)" in main
    assert "deps.MarketCalendar.Start()" not in main
    assert "crate::official_calendar::import::producer::start(data_root);" in source(
        "core-engine-rust/src/data_integrity_ledger.rs"
    )
    assert re.findall(r'app\.(Get|Post|All)\("([^"]+)"', main) == [
        ("Get", "/metrics"), ("All", "/api/engine/*")
    ]
    assert 'g.Post("/execute"' not in source("api-gateway-go/handlers/strategies.go")
    assert "RegisterN18Supervised(g, d)" not in source("api-gateway-go/handlers/system_ops.go")


def test_badrow_nginx_exposes_metadata_only_and_migrates_before_collectors():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    for route, method in (
        ('location ~ "^/api/candles/provider-bad-rows(/summary|/[a-f0-9]{64}(/history|/neighbors)?)?$" {', "GET"),
        ("location ~ ^/api/system/ops/provider-bad-rows/(approve|revoke|refetch)$ {", "POST"),
        ("location ~ ^/api/system/ops/provider-bad-rows/refetch/[A-Za-z0-9@._:-]+$ {", "GET"),
    ):
        block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
        assert f"limit_except {method} {{ deny all; }}" in block
        assert "proxy_pass $up_api$request_uri;" in block
        assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
    main = source("core-engine-rust/src/main.rs")
    assert main.index("provider_bad_rows::ensure_migrated") < main.index("candle_ingestion::bootstrap")
    gateway = source("api-gateway-go/handlers/provider_bad_rows.go")
    assert 'public.Get("/:id", op.RequireOperator' in gateway
    assert 'public.Get("/:id/history", op.RequireOperator' in gateway
    assert 'api.Group("/system/ops/provider-bad-rows", op.RequireOperator)' in gateway

def test_backtest_confirmed_end_date_nginx_is_exact_and_read_only():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    route = "location = /api/backtest/confirmed-end-date {"
    block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
    assert "limit_except GET { deny all; }" in block
    assert "proxy_pass $up_api$request_uri;" in block
    assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
    frontend = source("backtester/frontend/src/app/backtest/page.tsx")
    assert "`/api/backtest/confirmed-end-date?${new URLSearchParams" in frontend
    gateway = source("api-gateway-go/handlers/backtest.go")
    assert 'g.Get("/confirmed-end-date"' in gateway


def test_symbol_master_nginx_allows_only_exact_collection_posts():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    collect = "location ~ ^/api/(symbols|us-symbols)/collect$"
    read = "location ~ ^/api/(strategies(/[^/]+)?|symbols/(search|overseas/search|status|[^/]+))$"
    assert nginx.index(collect) < nginx.index(read)
    collect_block = nginx.split(collect, 1)[1].split("\n        }", 1)[0]
    read_block = nginx.split(read, 1)[1].split("\n        }", 1)[0]
    assert "limit_except POST { deny all; }" in collect_block
    assert "proxy_pass $up_api$request_uri;" in collect_block
    assert "limit_except GET { deny all; }" in read_block
    pattern = re.compile(r"^/api/(symbols|us-symbols)/collect$")
    assert pattern.fullmatch("/api/symbols/collect")
    assert pattern.fullmatch("/api/us-symbols/collect")
    assert not pattern.fullmatch("/api/symbols/other")
    assert "location /api/ { return 404; }" in nginx


def test_strategy_editor_nginx_routes_preserve_method_and_fallback_boundaries():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    routes = re.findall(r'location ~ (\S+) \{\n(.*?)\n        }', nginx, re.S)

    def matching_blocks(path):
        return [block for pattern, block in routes if re.fullmatch(pattern.strip('"'), path)]

    for path, methods in (
        ("/api/backtest/check", "POST"),
        ("/api/strategies/build", "POST"),
        ("/api/files/import", "POST"),
        ("/api/strategies/saved-strategy/yaml", "GET PUT"),
        ("/api/strategies/saved-strategy", "GET"),
        ("/api/strategies/categories", "GET"),
        ("/api/files/templates", "GET"),
        ("/api/files/templates/example", "GET"),
        ("/api/files/templates/example/download", "GET"),
        ("/api/files/export/saved-strategy", "GET"),
    ):
        blocks = matching_blocks(path)
        assert blocks, path
        # nginx uses the first matching regex: /build must precede /:id.
        assert f"limit_except {methods} {{ deny all; }}" in blocks[0], path
        assert "proxy_pass $up_api$request_uri;" in blocks[0], path
    assert matching_blocks("/backtest/strategies")
    assert matching_blocks("/backtest/strategies/")
    for path in ("/api/x", "/api/files/check", "/api/strategies/a/execute",
                 "/api/files/templates/a/delete", "/backtest/api/strategies",
                 "/backtest/strategies/private"):
        assert not matching_blocks(path), path
    assert "location /api/ { return 404; }" in nginx

def test_coordinator_startup_exposes_market_data_execute_without_order_runtime():
    main = source("ls-coordinator/main.go").split("func main() {", 1)[1].split("\nfunc startWatchdog", 1)[0]
    assert re.findall(r'mux.HandleFunc\("([^"]+)"', main) == [
        "GET /v2/capabilities", "GET /health/live", "GET /health/ready", "GET /health",
        "GET /metrics", "GET /diagnostics/credential-identity", "GET /diagnostics/credential-status",
        "POST /v2/execute",
    ]
    assert "NewCandleEgress(coordinator, dataRoot)" in main
    for forbidden in ("NewEgress(", "registerN18", "serveWSToken", "orderGuard", "n18Readiness"):
        assert forbidden not in main
    # U27-3: issuance implementation cannot survive as a dormant alternative.
    coordinator_sources = "\n".join(path.read_text() for path in (ROOT / "ls-coordinator").glob("*.go") if not path.name.endswith("_test.go"))
    for symbol in ("WSToken", "WSTokenForKey", "serveWSToken"):
        assert not re.search(r"func (?:\([^\n]*\) )?" + symbol + r"\(", coordinator_sources)
    assert "/v2/ws-token" not in main
    egress = source("ls-coordinator/egress.go")
    constructor = egress.split("func NewCandleEgress(", 1)[1]
    installed = re.search(r'\[\]string\{([^}]+)\}', constructor).group(1)
    # Fixed complete read-only TR inventory; neither filtering Order=false nor
    # accepting every future contract silently expands the production surface.
    assert set(re.findall(r'"([^"]+)"', installed)) == set("""
        t2111 t2112 t2424 t8434 t9943 t1405 t1752 t1101 t1102 t3320 t3518 t3521
        t1665 t8412 t8451 t8452 g3101 g3104 g3106 g3190 t9945 t1926 t1927 t1941 t8430 t8436
        t1901 t1904 t1950 t1971 t1702 t1602 t1514 t8424 t1511 t2541 t8409 t8429
        o3101 o3105 o3106 g3203 g3204 t2216 t8461 t8464 t8465 t8466 o3103 o3108 o3117 o3139
    """.split())
    transport = egress.split("func newEgressTransport(", 1)[1].split("func (e *Egress) observeCredential", 1)[0]
    for forbidden in ("orderguard.NewGate", "newOrderJournal", "initN18", "restoreUnresolvedOrders"):
        assert forbidden not in constructor + transport

def test_candle_readiness_has_no_wts_gate_or_core_upstream_cycle():
    health = source("api-gateway-go/handlers/health.go")
    assert re.findall(r'probeUpstream\("([^"]+)"', health) == ["rust", "lean", "ls_coordinator"]
    core = source("core-engine-rust/src/main.rs").split("async fn health_ready(", 1)[1].split("fn health_payload", 1)[0]
    for forbidden in ("temporary_order_policy", "n18_supervised", "watch_bot", "reqwest", "gateway_internal_url"):
        assert forbidden not in core + health
    assert 'payload["series_ledger"]["ready"] == true' in core
    assert "calendar_contract::readiness" in core
    assert "calendarReaderReadiness()" in health

def test_context_service_is_absent_from_candle_compose() -> None:
    compose = yaml.safe_load((ROOT.parents[1] / "docker-compose.yml").read_text(encoding="utf-8"))
    assert "context-service" not in compose["services"]

def test_candle_gateway_has_no_fill_endpoint_or_feed_implementation():
    handlers = ROOT / "api-gateway-go/handlers"
    assert not (handlers / "fill_stream.go").exists()
    for path in handlers.glob("*.go"):
        if not path.name.endswith("_test.go"):
            assert "/internal/fills" not in path.read_text(), path
    assert not list((ROOT / "ls-market-feed").rglob("*.go"))


def test_backtest_jobs_nginx_is_exact_and_read_only():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    route = "location = /api/backtest/jobs {"
    block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
    assert "limit_except GET { deny all; }" in block
    assert "proxy_pass $up_api$request_uri;" in block
    assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
