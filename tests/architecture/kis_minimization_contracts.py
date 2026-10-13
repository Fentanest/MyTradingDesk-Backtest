# 결론: 자동 KIS transport는 exact investor surface, private candle ingestion,
# N1 달력 증거 수집, U2 portfolio_read 잔고 3-tuple만 허용한다.
# 기각: origin 이름이나 market 파일 패턴만으로 허용 범위를 넓히지 않는다.
# V1c 결론: 국내지수 호환 경로의 candle-store 근거는 의미 문자열로 검사한다.
# gofmt 열 맞춤 공백은 동작을 설명하지 못하므로 계약 증거로 삼는 안을 기각했다.
from __future__ import annotations

from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]

def _read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")

def test_execution_provider_missing_is_fail_closed_at_gateway_and_watch_bot() -> None:
    gateway_context = _read(
        "apps/open-trading-api/api-gateway-go/handlers/execution_context.go"
    )
    gateway_main = _read("apps/open-trading-api/api-gateway-go/main.go")

    assert 'case "kis":' in gateway_context
    assert 'return ""' in gateway_context
    assert "DefaultExecutionBroker()" not in gateway_context
    startup = gateway_main.split("func main() {", 1)[1].split("\nfunc gatewayCORS", 1)[0]
    assert "handlers.RequireExecutionProvider(deps)" not in startup

def test_kis_outbound_metrics_include_origin_and_auth_tokenp() -> None:
    gateway_metrics = _read("apps/open-trading-api/api-gateway-go/kis/metrics.go")
    gateway_auth = _read("apps/open-trading-api/api-gateway-go/auth/auth.go")
    gateway_main = _read("apps/open-trading-api/api-gateway-go/main.go")
    gateway_client = _read("apps/open-trading-api/api-gateway-go/kis/client.go")
    core_metrics = _read("apps/open-trading-api/core-engine-rust/src/observability.rs")

    assert 'origin=%q' in gateway_metrics
    assert 'Path: "/oauth2/tokenP"' in gateway_auth
    assert 'TRID: "oauth2/tokenP"' in gateway_auth
    assert "SetOutboundObserver(kisClient.ObserveAuthOutbound)" in gateway_main
    # 사용자 2026-09-01 예외: 투자자 수급 0403/0433/0416만 method+path+TR
    # 정확 일치로 자동 허용한다. origin 문자열만으로는 절대 통과하지 않는다.
    assert "allowedAutomaticMarketData(method, path, trID)" in gateway_client
    assert 'origin != "market_data" || !allowedAutomaticMarketData' in gateway_client
    automatic_allowlist = gateway_client.split(
        "func allowedAutomaticMarketData", 1
    )[1].split("// Call invokes", 1)[0]
    assert "HHDFC55010000" not in automatic_allowlist
    for tr_id in ("FHPTJ04030000", "FHKST644400C0", "HHPTJ04160200"):
        assert gateway_client.count(tr_id) == 1
    assert 'origin != "portfolio_read" || !allowedPortfolioRead(method, path, trID)' in gateway_client
    portfolio_allowlist = gateway_client.split("func allowedPortfolioRead", 1)[1].split(
        "// Call invokes", 1
    )[0]
    for method_path_tr in (
        ("/uapi/domestic-stock/v1/trading/inquire-balance", "TTTC8434R"),
        ("/uapi/overseas-stock/v1/trading/inquire-balance", "TTTS3012R"),
        ("/uapi/overseas-stock/v1/trading/inquire-present-balance", "CTRP6504R"),
    ):
        assert all(value in portfolio_allowlist for value in method_path_tr)
    assert 'origin=\\"{}\\"' in core_metrics

def test_automatic_market_data_consumers_do_not_fall_back_to_kis() -> None:
    market = _read("apps/open-trading-api/api-gateway-go/handlers/market.go")
    batch = _read("apps/open-trading-api/api-gateway-go/handlers/market_batch.go")
    daily = _read("apps/open-trading-api/api-gateway-go/handlers/market_daily.go")
    trends = _read("apps/open-trading-api/api-gateway-go/handlers/market_trends.go")
    investor = _read(
        "apps/open-trading-api/api-gateway-go/handlers/market_investor_aggregates.go"
    )

    assert "kisFallback" not in market
    assert "d.KIS.Call(" not in market
    assert "fetchKISBatchPriceRows" not in batch
    assert "d.KIS.Call(" not in daily
    assert "HHDFS00000300" not in trends
    assert "r.deps.KIS.Call(" not in trends
    assert "former file also contained disabled KIS" in investor
    assert "d.KIS.Call(" not in investor

def test_broad_default_deny_gate_covers_new_automatic_market_data_files() -> None:
    """새 Go/Rust/Python 런타임 파일도 자동 KIS transport를 되살릴 수 없어야 한다."""

    handler_root = ROOT / "apps/open-trading-api/api-gateway-go/handlers"
    automatic_market_files = sorted(
        path
        for path in handler_root.glob("market*.go")
        if not path.name.endswith("_test.go")
    )
    assert automatic_market_files
    offenders = []
    for path in automatic_market_files:
        source = path.read_text(encoding="utf-8")
        if "d.KIS.Call(" in source or "r.deps.KIS.Call(" in source:
            offenders.append(path.relative_to(ROOT).as_posix())
    assert offenders == []

    # 배포되는 Go 전체 트리를 재귀로 훑는다. KIS transport는 Gateway의 명시
    # 주문/계좌, generated 수동 호환, 수동 TR proxy, private ingestion의
    # exact 파일에만 존재할 수 있다. 각 자동 origin의 tuple gate와 중첩된다.
    allowed_gateway_kis = {
        "apps/open-trading-api/api-gateway-go/handlers/candle_ingestion.go",
        # N1 달력 정본의 immutable provider cache: 국내 CTCA0903R은 KST 일자별
        # 1회, 미국은 exact-date KIS DJI + LS SPY 증거만 수집한다.
        "apps/open-trading-api/api-gateway-go/handlers/market_calendar.go",
        "apps/open-trading-api/api-gateway-go/handlers/kis_normalize.go",
        # 사용자 2026-09-01 결정: 아래 한 파일만 0403/0433/0416 투자자
        # market_data 예외 transport를 소유한다. client exact tuple gate와 중첩.
        "apps/open-trading-api/api-gateway-go/handlers/kis_investor_surface.go",
        # Phase-3 수동 자격증명 검증: operator challenge/원장 뒤 고정
        # 삼성전자 현재가 조회 1건만 허용하며 자동 스케줄·키움 호출은 없다.
        "apps/open-trading-api/api-gateway-go/handlers/system_ops.go",
        # U2 전 계좌 read는 portfolio_read exact 3-tuple이고, HTTP GET은
        # 무토큰 exact DTO다. snapshot mutation만 operator 원장을 재사용한다.
        "apps/open-trading-api/api-gateway-go/handlers/portfolio_source.go",
        "apps/open-trading-api/api-gateway-go/handlers/tr_proxy.go",
    }
    unexpected_gateway_kis = []
    go_runtime_root = ROOT / "apps/open-trading-api"
    go_runtime_files = sorted(go_runtime_root.rglob("*.go"))
    for path in go_runtime_files:
        if path.name.endswith("_test.go"):
            continue
        source = path.read_text(encoding="utf-8")
        relative = path.relative_to(ROOT).as_posix()
        if ("KIS.Call(" in source or "KIS.CallWithHeaders(" in source) and relative not in allowed_gateway_kis:
            unexpected_gateway_kis.append(path.relative_to(ROOT).as_posix())
    assert unexpected_gateway_kis == []

    gateway_main = _read("apps/open-trading-api/api-gateway-go/main.go")
    portfolio_http = _read(
        "apps/open-trading-api/api-gateway-go/handlers/portfolio_http.go"
    )
    assert 'RegisterPortfolioPublic(api.Group("/portfolio"), deps)' not in gateway_main
    assert 'RegisterPortfolio(api.Group("/portfolio", deps.Operator.RequireOperator), deps)' not in gateway_main
    assert 'OperationClass: "portfolio_snapshot_capture"' in portfolio_http
    assert "authorizeOperatorOperation(c, deps, binding, body.ChallengeID)" in portfolio_http
    assert "RecordLedgerResult(" in portfolio_http
    portfolio_public = _read(
        "apps/open-trading-api/api-gateway-go/handlers/portfolio_public.go"
    )
    for route in ("snapshots", "overview", "performance", "public-performance"):
        assert f'group.Get("/{route}"' in portfolio_public
    portfolio_source = _read(
        "apps/open-trading-api/api-gateway-go/handlers/portfolio_source.go"
    )
    assert portfolio_source.count("portfolioReadKISContext(ctx)") == 3
    assert "manualKISContext" not in portfolio_source
    assert "request.Mode == portfoliomodel.RefreshDailyFull" in portfolio_source
    assert "if includeLedger {" in portfolio_source

    system_ops = _read(
        "apps/open-trading-api/api-gateway-go/handlers/system_ops.go"
    )
    assert "d.KIS.Call(manualKISOperationContext(ctx)" in system_ops
    assert '"/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100"' in system_ops
    assert '"FID_INPUT_ISCD": "005930"' in system_ops

    ingestion = _read(
        "apps/open-trading-api/api-gateway-go/handlers/candle_ingestion.go"
    )
    assert ingestion.count("d.KIS.CallWithHeaders(") == 2
    assert "bondSecurityMaxPages = 10" in ingestion
    assert 'const bondSecurityChartTR = "FHKBJ773701C0"' in ingestion
    assert 'const overseasIndexEvidenceTR = "FHKST03030100"' in ingestion
    assert '"FID_COND_MRKT_DIV_CODE": "N"' in ingestion
    assert "overseasIndexEvidenceTuples" in ingestion
    assert "ingestionKISContext(c.Context())" in ingestion

    # Auth manager의 tokenP는 KIS client보다 앞에서 직접 송신한다. 현재 호출점
    # 전부가 manual/execution origin을 명시하고, Manager 자체도 미분류를 거부해야 한다.
    token_calls: list[tuple[str, str]] = []
    token_pattern = re.compile(
        r"d\.Auth\.Token\(\s*(manualKISContext|executionKISContext)\(c\)",
        re.MULTILINE,
    )
    for path in go_runtime_files:
        if path.name.endswith("_test.go"):
            continue
        source = path.read_text(encoding="utf-8")
        direct_count = source.count("d.Auth.Token(")
        if direct_count == 0:
            continue
        matches = token_pattern.findall(source)
        assert len(matches) == direct_count, path.relative_to(ROOT).as_posix()
        token_calls.extend((path.relative_to(ROOT).as_posix(), origin) for origin in matches)
    assert sorted(token_calls) == sorted(
        [
            ("apps/open-trading-api/api-gateway-go/handlers/auth.go", "manualKISContext"),
            ("apps/open-trading-api/api-gateway-go/handlers/auth.go", "manualKISContext"),
            ("apps/open-trading-api/api-gateway-go/handlers/auth.go", "manualKISContext"),
        ]
    )
    gateway_auth = _read("apps/open-trading-api/api-gateway-go/auth/auth.go")
    assert 'KIS token origin %q is denied' in gateway_auth

    # Core에서 레거시 KIS chart 함수의 호출을 새 파일에 다시 붙이지 못하게 한다.
    core_root = ROOT / "apps/open-trading-api/core-engine-rust/src"
    unexpected_core_kis = []
    for path in core_root.rglob("*.rs"):
        source = path.read_text(encoding="utf-8")
        if "kis_rest::fetch_" in source or 'credentials(Mode::Prod, "market_data")' in source:
            unexpected_core_kis.append(path.relative_to(ROOT).as_posix())
    assert unexpected_core_kis == []

    # 현재 배포되는 Python 분석/백테스트 경로도 파일 목록 고정 없이 전수 검사한다.
    python_roots = (
        ROOT / "apps/open-trading-api/backtester/lean_backend",
        ROOT / "scripts",
    )
    forbidden_python = (
        "/api/domestic-stock/quote/inquire-time-dailychartprice",
        "/api/overseas-stock/quote/inquire-daily-chartprice",
        "/oauth2/tokenP",
        "HDFSASP0",
    )
    unexpected_python_kis = []
    for root in python_roots:
        for path in root.rglob("*.py"):
            source = path.read_text(encoding="utf-8")
            for token in forbidden_python:
                if token in source:
                    unexpected_python_kis.append(f"{path.relative_to(ROOT).as_posix()}:{token}")
    assert unexpected_python_kis == []

    auto_consumers = {
        "apps/open-trading-api/core-engine-rust/src/candle_store.rs": (
            "/api/domestic-stock/quote/inquire-time-dailychartprice",
            "/api/overseas-stock/quote/inquire-daily-chartprice",
        ),
        "apps/open-trading-api/core-engine-rust/src/series_fetch.rs": (
            "/api/domestic-stock/quote/inquire-",
            "/api/overseas-stock/quote/inquire-",
        ),
        "apps/open-trading-api/core-engine-rust/src/backtester/data_loader.rs": (
            "/api/domestic-stock/quote/inquire-",
            "/api/overseas-stock/quote/inquire-",
        ),
        "apps/open-trading-api/backtester/lean_backend/gateway_client.py": (
            "/api/domestic-stock/quote/inquire-time-dailychartprice",
            "/api/overseas-stock/quote/inquire-daily-chartprice",
        ),
    }
    reintroduced = []
    for relative, forbidden_tokens in auto_consumers.items():
        source = _read(relative)
        for token in forbidden_tokens:
            if token in source:
                reintroduced.append(f"{relative}:{token}")
    assert reintroduced == []

def test_custom_live_root_and_store_chart_route_precedes_generated_kis_route() -> None:
    market = _read("apps/open-trading-api/api-gateway-go/handlers/market.go")
    index_handler = _read(
        "apps/open-trading-api/api-gateway-go/handlers/market_index_time.go"
    )

    custom = 'g.Get("/inquire-index-timeprice", marketIndexTimeprice(d))'
    generated = "RegisterDomesticStockQuoteGenerated(g, d)"
    assert 0 <= market.index(custom) < market.index(generated)
    assert '"/api/ls/index-quote/"' in index_handler
    assert '"/api/candles/history/index_kr/krx/"' in index_handler
    assert re.search(r'"source":\s*"ls-t1511"', index_handler)
    assert re.search(r'"chart_source":\s*"candle-store"', index_handler)
    assert '"/api/ls/index-minute/"' not in index_handler

def test_backtest_and_strategy_preview_execute_do_not_issue_kis_tokenp() -> None:
    backtest = _read("apps/open-trading-api/api-gateway-go/handlers/backtest.go")
    strategies = _read("apps/open-trading-api/api-gateway-go/handlers/strategies.go")

    assert "forwardRustJSONWithAuth" not in backtest
    assert "forwardLeanJSONWithAuth" not in backtest
    assert 'proxyToRust(c, d, fiber.MethodPost, "/api/backtest/run")' in backtest
    assert 'proxyToLean(c, d, fiber.MethodPost, "/api/backtest/run")' in backtest
    assert 'g.Post("/execute"' not in strategies
    preview = strategies.split('g.Post("/preview"', 1)[1].split('g.Get("/:id"', 1)[0]
    assert "proxyToRust" in preview and "forwardRustJSONWithAuth" not in preview

def test_k2_ls_meaning_preservation_and_cftc_admission_are_wired() -> None:
    ls_rest = _read("apps/open-trading-api/core-engine-rust/src/ls_rest.rs")
    gateway_market = _read("apps/open-trading-api/api-gateway-go/handlers/market.go")
    gateway_us = _read(
        "apps/open-trading-api/api-gateway-go/handlers/overseas_index_time.go"
    )

    for tr in ("t1102", "t3320", "t1926", "g3101"):
        assert tr in ls_rest
    assert "fetch_domestic_future_multi_quotes" not in ls_rest
    assert '"/api/ls/domestic-fundamentals/"' in gateway_market
    assert '"/api/ls/overseas-quote/"' in gateway_us

def test_coordinator_is_fail_closed_durable_and_uses_progress_not_daily_quota() -> None:
    coordinator = _read("apps/open-trading-api/ls-coordinator/coordinator.go")
    gateway = _read("apps/open-trading-api/api-gateway-go/ls/coordinator.go")
    gateway_symbols = _read(
        "apps/open-trading-api/api-gateway-go/handlers/symbols.go"
    )
    ls_rest = _read("apps/open-trading-api/core-engine-rust/src/ls_rest.rs")
    rust_coordinator = _read(
        "apps/open-trading-api/core-engine-rust/src/ls_coordinator.rs"
    )
    python_coordinator = _read("scripts/ls_request_coordinator.py")
    frontend_execution = _read(
        "apps/open-trading-api/strategy_builder/frontend/src/types/execution.ts"
    )
    trend_recorder = _read(
        "apps/open-trading-api/api-gateway-go/handlers/market_trends.go"
    )
    trend_storage = _read(
        "apps/open-trading-api/api-gateway-go/handlers/market_trends_storage.go"
    )

    assert "reportIsRunaway" in coordinator
    assert "repeatedCursor" in coordinator
    assert "runawayExpectedMultiplier" in coordinator
    assert "restoreRateState" in coordinator
    assert "rotateLedgerIfNeeded" in coordinator
    assert "migrateLedgerModes" in coordinator
    assert "shutdown_reject" in coordinator
    assert "restart_restore" in coordinator
    assert "0o640" in coordinator and "0o750" in coordinator
    assert "standalone LS REST is disabled" in gateway
    assert '"/v2/execute"' in gateway
    assert "OutcomeUnknown" in gateway
    # g3190 is the sole multi-page Gateway caller. It is a documented local
    # exception to per-permit done:true and must retain both finite-page and
    # same-cursor stops.
    assert "lsOverseasMaxPages       = 10" in gateway_symbols
    assert gateway_symbols.count(".CallWithContinuation(") == 1
    assert 'if next == "" || next == cursor {' in gateway_symbols
    assert "maxAttempts := 3" in gateway
    assert "fn ls_retry_delay" in ls_rest
    assert "let coordinator = crate::ls_coordinator::Client::from_env()?" in ls_rest
    assert "self.pace().await" not in ls_rest
    assert "fn coordinator_retry_delay" in rust_coordinator
    assert "pub struct ExecuteResponse" in rust_coordinator
    assert "outcome_unknown" in rust_coordinator
    assert 'send_coordinated(' in ls_rest
    assert '"t8451"' in ls_rest and '"t8452"' in ls_rest
    assert "200 * attempt" not in rust_coordinator
    assert "random.uniform(0.8, 1.2)" in python_coordinator
    assert "2**attempt" in python_coordinator
    # P4b removed consumer-owned full-history wrappers. The background writer
    # and explicit today-leg APIs remain, but a read miss must enter E1 instead.
    assert "fetch_minute_chart_interactive" not in ls_rest
    assert "fetch_daily_chart_interactive" not in ls_rest
    historical_reader = _read(
        "apps/open-trading-api/core-engine-rust/src/historical_reader.rs"
    )
    assert "ConsumerStoreMiss" in historical_reader
    assert "submit_store_miss" in historical_reader
    assert '"interactive-market-data"' in ls_rest
    assert "InvalidExecutionBrokerProviderError" in frontend_execution
    assert "throw new InvalidExecutionBrokerProviderError(value)" in frontend_execution
    assert "batchCache := map[string]trendBatchResult{}" in trend_recorder
    assert "len(cfg.Domestic) == 0 && len(cfg.Overseas) == 0" in trend_storage

def test_execution_client_and_overseas_use_shared_scoped_singleflight() -> None:
    client = _read(
        "apps/open-trading-api/strategy_builder/frontend/src/lib/api/client.ts"
    )
    overseas = _read(
        "apps/open-trading-api/strategy_builder/frontend/src/lib/api/overseas-market.ts"
    )

    assert "apiGetSharedExecution" in client
    for scope in (
        "getStoredUserId()",
        "getStoredTradeMode()",
        "getStoredExecutionBroker()",
        "getStoredExecutionProfile()",
    ):
        assert scope in client
    assert "sharedExecutionReads.delete(key)" in client
    assert overseas.count("apiGetSharedExecution") >= 3

def test_ui_nps_context_and_watch_bot_use_ls_without_generated_kis_consumers() -> None:
    investor_desk = _read(
        "apps/open-trading-api/api-gateway-go/handlers/market_investor_aggregate_desk.go"
    )

    # 생성 KIS consumer를 되살린 것이 아니라 Gateway 영속 recorder 계약을 쓴다.
    observer = _read("scripts/observe-ls-live-gates.py")
    assert '"o3101"' in observer
    assert '"o3105"' in observer
    assert '"o3106"' in observer
    # W1 사용자 결정: 투자자 집계만 공식 0440 단일 tuple을 exact 예외로 쓴다.
    assert 'kisInvestorAggregatePath        = "/uapi/domestic-stock/v1/quotations/foreign-institution-total"' in investor_desk
    assert 'kisInvestorAggregateTRID        = "FHPTJ04400000"' in investor_desk
    assert "validKISInvestorQuery(kisInvestorAggregatePath, kisInvestorAggregateTRID, query)" in investor_desk
    assert "fetchCachedInvestorAggregateKIS" in investor_desk
    assert 'aggregateSource == "ls-store"' not in investor_desk

def test_u3_observer_is_not_an_investor_series_producer() -> None:
    """U3 timer 비활성과 장중 이력 결손을 다시 인과로 묶지 못하게 한다."""

    observer = _read("scripts/observe-ls-live-gates.py")
    investor_observer = observer.split("def observe_investor", 1)[1].split(
        "def observe_", 1
    )[0]

    assert 'subscribe(["md:investor:raw-stream"]' in investor_observer
    assert "publish" not in investor_observer.lower()

def test_engine_and_lean_backtests_have_no_automatic_kis_data_fallback() -> None:
    candle_store = _read(
        "apps/open-trading-api/core-engine-rust/src/candle_store.rs"
    )
    series_fetch = _read(
        "apps/open-trading-api/core-engine-rust/src/series_fetch.rs"
    )
    rust_loader = _read(
        "apps/open-trading-api/core-engine-rust/src/backtester/data_loader.rs"
    )
    lean_gateway = _read(
        "apps/open-trading-api/backtester/lean_backend/gateway_client.py"
    )
    lean_service = _read(
        "apps/open-trading-api/backtester/lean_backend/service.py"
    )

    assert "kis_rest::fetch_daily_chart(" not in candle_store
    assert 'credentials(Mode::Prod, "market_data")' not in candle_store
    assert "kis_rest" not in series_fetch
    assert "kis_rest" not in rust_loader
    assert "/api/domestic-stock/quote/inquire-time-dailychartprice" not in lean_gateway
    assert "/api/overseas-stock/quote/inquire-daily-chartprice" not in lean_gateway
    assert 'source="kis_daily_chart"' not in lean_service
    assert 'source="kis_intraday_daily_chart"' not in lean_service
    assert 'source="kis_index_daily_chart"' not in lean_service

def test_k4_master_legacy_and_runtime_documentation_gates_are_fail_closed() -> None:
    rust_master = _read("apps/open-trading-api/core-engine-rust/src/master.rs")
    nasdaq_master = _read(
        "apps/open-trading-api/core-engine-rust/src/nasdaq_master.rs"
    )
    legacy_data = _read(
        "apps/open-trading-api/backtester/kis_backtest/providers/kis/data.py"
    )
    legacy_ws = _read(
        "apps/open-trading-api/backtester/kis_backtest/providers/kis/websocket.py"
    )
    compose = _read("docker-compose.yml")
    lean_app = _read("apps/open-trading-api/backtester/lean_backend/app.py")
    openapi = _read("docs/open-trading-api/openapi.yaml")
    structure = _read("PROJECT_STRUCTURE_AND_SERVICES.md")

    assert "pub fn parse_t8436" in rust_master
    assert "pub async fn collect_all" not in rust_master
    assert '"P" => "AMS"' not in nasdaq_master
    assert '"Z" => "AMS"' not in nasdaq_master
    assert '"V" => "AMS"' not in nasdaq_master
    assert "ls_subscription_probe_passed = false" in nasdaq_master
    assert "&& ls_subscription_probe_passed" in nasdaq_master
    assert "does not promote `us-symbols.json`" in nasdaq_master

    assert "class KISDataProvider" in legacy_data
    assert "raise KISError(" in legacy_data
    assert "requests" not in legacy_data
    assert "KIS market-data WebSocket is disabled" in legacy_ws
    assert "TRADING_API_GATEWAY_URL:" in compose
    assert "KIS_API_BASE_URL:" not in compose
    assert '"TRADING_API_GATEWAY_URL"' in lean_app
    assert "x-runtime-market-data-policy:" in openapi
    assert "explicit-manual-compatibility-only" in openapi
    assert "결손을 KIS 시세로 자동 보충하지 않으며" in structure
