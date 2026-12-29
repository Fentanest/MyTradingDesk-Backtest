"""Candle startup excludes live-order and WTS state; route inventories are not frozen."""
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
def test_core_candle_startup_has_zero_wts_entries():
    main = source("core-engine-rust/src/main.rs")
    state = source("core-engine-rust/src/state.rs")
    routes = re.findall(r'\.route\(\s*"([^"]+)"', main)
    assert not (set(routes) & WTS_CORE_ROUTES)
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

def test_gateway_registers_only_fixed_candle_backtest_surface():
    main = source("api-gateway-go/main.go").split("func registerGatewayRoutes(", 1)[1].split("\nfunc gatewayCORS", 1)[0]
    assert re.findall(r'handlers\.(Register\w+)\(', main) == [
        "RegisterHealth", "RegisterMarketCalendarQuery", "RegisterStrategies", "RegisterStrategySignalPreview",
        "RegisterFiles", "RegisterSymbols", "RegisterSymbolMasterCollections", "RegisterBacktest", "RegisterWorkspaceState",
        "RegisterCandleIngestionPublic", "RegisterCollectionTargets", "RegisterScreener", "RegisterProviderBadRows", "RegisterSystem", "RegisterSystemOps",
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
    assert re.findall(r'app\.(Get|Post|All)\("([^"]+)"', main) == [("Get", "/metrics")]
    assert "/api/engine/*" not in main and "forwardEngine" not in source("api-gateway-go/main.go")
    assert not re.search(r'AllowOrigins\s*:\s*"\*"', source("api-gateway-go/main.go"))
    assert 'app.Group("/internal/candle-ingestion", requireInternalIngestionBoundary)' in main
    sec = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    for needle in ("server_tokens off;", "X-Content-Type-Options", "X-Frame-Options", "Referrer-Policy"):
        assert needle in sec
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


def test_signal_preview_nginx_and_gateway_route_are_exact_post_only():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    route = "location = /api/strategy/signal-preview {"
    assert nginx.count(route) == 1
    block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
    assert "limit_except POST { deny all; }" in block
    assert "proxy_pass $up_api$request_uri;" in block
    assert "DELETE" not in block
    assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
    # allowlist and Go route must match exactly.
    main = source("api-gateway-go/main.go")
    handlers = source("api-gateway-go/handlers/strategies.go")
    assert "handlers.RegisterStrategySignalPreview(api, deps)" in main
    assert 'api.Post("/strategy/signal-preview"' in handlers
    assert "/api/strategy/signal-preview" in source("core-engine-rust/src/main.rs")


def test_strategy_editor_nginx_routes_preserve_method_and_fallback_boundaries():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    routes = re.findall(r'location ~ (\S+) \{\n(.*?)\n        }', nginx, re.S)

    def matching_blocks(path):
        return [block for pattern, block in routes if re.fullmatch(pattern.strip('"'), path)]

    for path, methods in (
        ("/api/backtest/check", "POST"),
        ("/api/strategies/build", "POST"),
        ("/api/files/import", "POST"),
        ("/api/strategies/saved-strategy/yaml", "GET PUT DELETE"),
        ("/api/strategies/saved-strategy", "GET"),
        ("/api/strategies/categories", "GET"),
        ("/api/strategies/saved-strategy/versions", "GET"),
        ("/api/strategies/saved-strategy/versions/20260101T000000Z-0123456789ab", "GET"),
        ("/api/strategies/saved-strategy/versions/20260101T000000Z-0123456789ab/restore", "POST"),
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
    # BT #83-B2: DELETE/PUT never reach history; the Go routes must match.
    for path in ("/api/strategies/a/versions", "/api/strategies/a/versions/v",
                 "/api/strategies/a/versions/v/restore"):
        assert "DELETE" not in matching_blocks(path)[0].split("limit_except", 1)[1].split("{", 1)[0]
    history = source("api-gateway-go/handlers/strategy_history.go")
    assert 'g.Delete("/:id/yaml"' in source("api-gateway-go/handlers/strategies.go")
    assert 'g.Get("/:id/versions"' in history and 'g.Get("/:id/versions/:version_id"' in history
    assert 'g.Post("/:id/versions/:version_id/restore"' in history and "g.Delete" not in history
    assert not matching_blocks("/api/strategies/a/versions/v/restore/x")
    assert not matching_blocks("/api/strategies/a/versions/v/other/x")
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
    assert "calendar := calendarReaderReadinessFor(d)" in health
    assert '"calendar_reader": calendar' in health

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


def test_backtest_cancel_nginx_is_post_only_and_job_delete_stays_closed():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    route = "location ~ ^/api/backtest/[^/]+/cancel$ {"
    assert nginx.count(route) == 1
    block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
    assert "limit_except POST { deny all; }" in block
    assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
    allowed = _nginx_allows()
    assert allowed("/api/backtest/bt-1/cancel", "POST")
    for method in ("GET", "DELETE", "PUT"):
        assert not allowed("/api/backtest/bt-1/cancel", method), method
    for method in ("DELETE", "PUT", "POST"):
        assert not allowed("/api/backtest/bt-1", method), method
    assert not allowed("/api/backtest/bt-1/cancel/extra", "POST")
    assert 'g.Post("/:job/cancel"' in source("api-gateway-go/handlers/backtest.go")


def _nginx_allows():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    end = nginx.index("location /api/ { return 404; }")
    blocks = re.findall(r'location (=|~) ("[^"]+"|\S+) \{\n(.*?)\n        \}', nginx[:end], re.S)
    rules = [(op, pat.strip('"'), body) for op, pat, body in blocks]

    def allowed(path, method):
        for op, pat, body in rules:
            if not (path == pat if op == "=" else re.search(pat, path)):
                continue
            m = re.search(r"limit_except ([^{]+) \{ deny all; \}", body)
            if m is None or method in m.group(1).split():
                return True
        return False
    return allowed


def test_collection_targets_nginx_allows_exclusions_but_rejects_other_markets_and_nesting():
    allowed = _nginx_allows()
    for path, method in (
        ("/api/collection-targets/kr/exclusions", "POST"),
        ("/api/collection-targets/us/exclusions", "POST"),
        ("/api/collection-targets/kr/exclusions/005930", "DELETE"),
        ("/api/collection-targets/us/exclusions/cik-0001500435__sym-GPRO__g-001", "DELETE"),
    ):
        assert allowed(path, method), f"{method} {path}"
    for path, method in (
        ("/api/collection-targets/jp/exclusions", "POST"),
        ("/api/collection-targets/kr/exclusions/005930/extra", "DELETE"),
    ):
        assert not allowed(path, method), f"{method} {path}"


def test_ops_session_nginx_is_exact_get_post_only_and_registered():
    nginx = (ROOT.parent / "web-gateway/nginx.conf").read_text()
    route = "location = /api/system/ops-session {"
    assert nginx.count(route) == 1
    block = nginx.split(route, 1)[1].split("\n        }", 1)[0]
    assert "limit_except GET POST { deny all; }" in block
    assert "proxy_pass $up_api$request_uri;" in block
    assert "proxy_hide_header Set-Cookie;" in nginx
    assert "proxy_next_upstream off;" in nginx
    assert 'proxy_set_header X-MTD-Internal-Caller "";' in nginx
    assert "proxy_pass_header Set-Cookie;" in block
    assert nginx.index(route) < nginx.index("location /api/ { return 404; }")
    allowed = _nginx_allows()
    for method in ("GET", "POST"):
        assert allowed("/api/system/ops-session", method), method
    for method in ("PUT", "DELETE", "PATCH"):
        assert not allowed("/api/system/ops-session", method), method
    assert not allowed("/api/system/ops-session/extra", "GET")
    assert not allowed("/api/system/ops-session/extra", "POST")
    # The session endpoints ride on RegisterSystem; the fixed top-level
    # handlers.Register* inventory in registerGatewayRoutes stays unchanged.
    status = source("api-gateway-go/handlers/system_status.go")
    system_fn = status.split("func RegisterSystem(", 1)[1].split("\n}", 1)[0]
    assert "registerOperatorSessionRoutes(g, d)" in system_fn
    handlers = "\n".join(
        path.read_text()
        for path in (ROOT / "api-gateway-go/handlers").glob("*.go")
        if not path.name.endswith("_test.go")
    )
    helper = handlers.split("func registerOperatorSessionRoutes(", 1)[1].split("\n}", 1)[0]
    assert 'g.Get("/ops-session"' in helper
    assert 'g.Post("/ops-session"' in helper
    main = source("api-gateway-go/main.go").split("func registerGatewayRoutes(", 1)[1].split("\nfunc gatewayCORS", 1)[0]
    assert re.findall(r'handlers\.(Register\w+)\(', main) == [
        "RegisterHealth", "RegisterMarketCalendarQuery", "RegisterStrategies", "RegisterStrategySignalPreview",
        "RegisterFiles", "RegisterSymbols", "RegisterSymbolMasterCollections", "RegisterBacktest", "RegisterWorkspaceState",
        "RegisterCandleIngestionPublic", "RegisterCollectionTargets", "RegisterScreener", "RegisterProviderBadRows", "RegisterSystem", "RegisterSystemOps",
        "RegisterCandleIngestion",
    ]


def test_bt70_ingestion_nginx_allowlist_matches_exact_routes_and_methods():
    allowed = _nginx_allows()
    base = "/api/system/ops/candle-ingestion/markets"
    gets = ["/api/candles/ingestion/timeframe-progress", f"{base}/kr/runs/status", f"{base}/us/runs/status"]
    posts = [f"{base}/{m}/{a}" for m in ("kr", "us") for a in ("backfill/start", "update")] + [f"{base}/us/deepen"]
    for p in gets:
        assert allowed(p, "GET") and not allowed(p, "POST"), p
    for p in posts:
        assert allowed(p, "POST") and not allowed(p, "GET"), p
    for p in (f"{base}/kr/deepen", f"{base}/jp/update", f"{base}/us/backfill/stop", f"{base}/jp/runs/status",
              "/api/candles/ingestion/timeframe-progress/extra"):
        assert not allowed(p, "GET") and not allowed(p, "POST"), p


def test_bt70_every_frontend_api_path_and_gateway_screen_route_is_in_nginx_allowlist():
    allowed = _nginx_allows()
    methods = ("GET", "POST", "PUT", "DELETE")
    # 동적 조각을 가진 호출은 실제로 만들 수 있는 값으로 펼친다.
    expand = {
        "/api/candles/ingestion/": ["requests", "coordinates"],
        "/api/system/ops/provider-bad-rows/abc": ["approve", "revoke", "refetch"],  # ${action}
        "/api/system/ops/candle-ingestion/markets/{m}/abc": ["backfill/start", "update"],  # ${path}
    }
    paths = set()
    src = ROOT / "backtester/frontend/src"
    for f in src.rglob("*.ts*"):
        if ".test." in f.name or "generated" in f.parts:
            continue
        for m in re.finditer(r"[`\"'](/api/[^`\"']*)[`\"']", f.read_text()):
            raw = m.group(1).split("?")[0]
            raw = re.sub(r"\$\{market[^}]*\}", "{m}", raw)
            raw = re.sub(r"\$\{[^}]*\}", "abc", raw)
            raw = raw.split("${")[0]
            if raw == "/api/system/ops/candle-ingestion":  # candle-reimport.ts root 상수, 조각은 아래 고정 목록으로 확인
                continue
            for tail in expand.get(raw, [""]):
                raw_ = raw[:-3] if tail and raw.endswith("abc") else raw
                for market in (("kr", "us") if "{m}" in raw else ("kr",)):
                    paths.add((raw_ + tail).replace("{m}", market))
    assert len(paths) >= 25, paths
    for path in sorted(paths):
        assert any(allowed(path, mt) for mt in methods), f"frontend path not allowed by nginx: {path}"
    ops = "/api/system/ops/candle-ingestion"
    for path in (f"{ops}/collectors/status", f"{ops}/reimport/abc", f"{ops}/period-reset/abc"):
        assert allowed(path, "GET"), path
    for path in (f"{ops}/collectors/drain", f"{ops}/reimport/inspect", f"{ops}/period-reset/apply"):
        assert allowed(path, "POST"), path
    assert "/api/candles/ingestion/timeframe-progress" in paths

    # Go 에 등록된 화면용 BT 경로
    go = source("api-gateway-go/handlers/candle_manual_ops.go")
    routes = re.findall(r'g\.(Get|Post)\("(/candle-ingestion/[^"]+)"', go)
    assert len(routes) == 4, routes
    for verb, route in routes:
        for market in ("kr", "us"):
            if market != "us" and route.endswith("/deepen"):
                continue
            path = "/api/system/ops" + route.replace(":market", market)
            assert allowed(path, verb.upper()), path
    ing = source("api-gateway-go/handlers/candle_ingestion.go")
    for name in re.search(r"range \[\]string\{([^}]*)\}", ing).group(1).replace('"', "").split(","):
        assert allowed("/api/candles/ingestion/" + name.strip(), "GET"), name
