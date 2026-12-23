// Go API Gateway for the KIS Open Trading API stack.
//   - Collects candles/calendar evidence and serves backtest clients.
//   - P1 (2026-10-22) removed the unregistered WTS modules; only code reachable
//     from the routes registered below remains (reachability list in BT-P1).
//
// Track D conclusion: `/app/data` is the gateway-private root and shared/candle/
// diagnostics/backtester domains are exact sub-mounts. A monolithic legacy bind
// and compatibility path probing are rejected. A configured credential-file
// boundary is startup-fatal on validation failure; warning-and-continue would
// turn a bad secret mount into a partially configured live gateway.
package main

import (
	"log"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/cors"
	"github.com/gofiber/fiber/v2/middleware/logger"
	"github.com/gofiber/fiber/v2/middleware/recover"

	"github.com/fentanest/mytradingdesk/pkg/svckit/envx"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

// registerGatewayRoutes installs the middleware chain and every gateway route.
func registerGatewayRoutes(app *fiber.App, deps *handlers.Deps, kisClient *kis.Client, cfgLoaded bool) {
	app.Use(handlers.StandardizeHTTPErrors)
	app.Use(recover.New())
	app.Use(logger.New())
	app.Use(gatewayCORS())
	app.Use(handlers.RejectLegacyTradeMode)
	handlers.RegisterHealth(app, deps, cfgLoaded)
	app.Get("/metrics", func(c *fiber.Ctx) error {
		c.Set(fiber.HeaderContentType, "text/plain; version=0.0.4; charset=utf-8")
		return c.SendString(kisClient.Metrics())
	})

	api := app.Group("/api")
	handlers.RegisterMarketCalendarQuery(api, deps)
	handlers.RegisterStrategies(api.Group("/strategies"), deps)
	handlers.RegisterStrategySignalPreview(api, deps)
	handlers.RegisterFiles(api.Group("/files"), deps)
	handlers.RegisterSymbols(api.Group("/symbols"), deps)
	handlers.RegisterSymbolMasterCollections(api, deps)
	handlers.RegisterBacktest(api.Group("/backtest"), deps)
	handlers.RegisterWorkspaceState(api.Group("/workspace"), deps)
	handlers.RegisterCandleIngestionPublic(api.Group("/candles/ingestion"), deps)
	handlers.RegisterCollectionTargets(api.Group("/collection-targets"), deps)
	handlers.RegisterScreener(api, deps)
	handlers.RegisterProviderBadRows(api, deps)
	handlers.RegisterSystem(api.Group("/system"), deps, cfgLoaded)
	// Authentication is installed on the entire operator group once. Handlers
	// below it cannot accidentally expose a mutation or manual credential probe.
	handlers.RegisterSystemOps(api.Group("/system/ops", deps.Operator.RequireOperator), deps)

	// Core-owned ingestion writer provider adapters. These are service-private
	// read-only market-data routes and never live below /api.
	handlers.RegisterCandleIngestion(app.Group("/internal/candle-ingestion", requireInternalIngestionBoundary), deps)
}

func main() {
	cfg, err := config.LoadConfig()
	if err != nil {
		if os.Getenv("API_GATEWAY_CREDENTIALS_DIR") != "" {
			log.Fatalf("credential-file startup validation failed: %v", err)
		}
		log.Printf("WARN: KIS environment load failed: %v", err)
	}

	dataRoot := defaultDataRoot()
	credentialRecorder := credentialstatus.New(dataRoot)
	authMgr := auth.NewManagerWithTokenCache(cfg, filepath.Join(dataRoot, "kis-runtime-tokens"))
	kisClient := kis.NewClient(authMgr)
	authMgr.SetOutboundObserver(kisClient.ObserveAuthOutbound)
	lsClient := lsbroker.NewClient(cfg)
	recordCredential := func(logicalCredential, operationClass, resultClass string) {
		if err := credentialRecorder.Record("api-gateway", logicalCredential, operationClass, resultClass); err != nil {
			log.Printf("credential observation recorder failed: %v", err)
		}
	}
	kisClient.SetCredentialObserver(recordCredential)
	operatorTokenFile := envDefault("OPERATOR_TOKEN_FILE", "/run/secrets/api-gateway/operator-token")

	deps := &handlers.Deps{
		Auth:               authMgr,
		KIS:                kisClient,
		LS:                 lsClient,
		RustEngine:         envDefault("RUST_ENGINE_URL", "http://core-engine:2998"),
		LeanBacktest:       envDefault("LEAN_BACKTESTER_URL", "http://lean-backtester:8002"),
		LSCoordinator:      envDefault("LS_COORDINATOR_URL", "http://ls-coordinator:2996"),
		DataRoot:           dataRoot,
		Operator:           handlers.NewOperatorControl(operatorTokenFile, dataRoot),
		CredentialRecorder: credentialRecorder,
	}
	deps.MarketCalendar = handlers.NewMarketCalendarService(deps)
	// Validate the calendar once in the background so /health/ready judges from
	// metadata instead of replaying the full history per probe.
	go deps.MarketCalendar.Warm()
	// CALIMP P3: readers remain; legacy calendar collectors no longer start.
	app := fiber.New(gatewayFiberConfig())

	registerGatewayRoutes(app, deps, kisClient, cfg != nil)

	port := envDefault("PORT", "2997")
	log.Printf("Starting Go API Gateway on :%s", port)
	log.Printf("  RUST_ENGINE_URL=%s", deps.RustEngine)
	log.Printf("  LEAN_BACKTESTER_URL=%s", deps.LeanBacktest)
	log.Printf("  LS_COORDINATOR_URL=%s", deps.LSCoordinator)
	log.Printf("  DATA_ROOT=%s", deps.DataRoot)
	if deps.Operator.Available() {
		log.Printf("  operator control: enabled (startup-loaded; rotation requires restart)")
	} else {
		log.Printf("  operator control: unavailable (protected mutations fail closed)")
	}
	if cfg == nil {
		log.Printf("  config: NOT LOADED — only health & cached endpoints work")
	}
	go func() {
		stop := make(chan os.Signal, 1)
		signal.Notify(stop, syscall.SIGINT, syscall.SIGTERM)
		defer signal.Stop(stop)
		<-stop
		_ = app.Shutdown()
	}()
	if err := app.Listen(":" + port); err != nil {
		log.Fatal(err)
	}
}

func gatewayCORS() fiber.Handler {
	return cors.New(cors.Config{
		AllowOriginsFunc: isLoopbackOrigin,
		AllowMethods:     "GET,POST,PUT,DELETE,PATCH,OPTIONS",
		AllowHeaders:     "Origin,Content-Type,Accept,Authorization,X-User-Id,X-Trade-Mode,X-Execution-Broker,X-Execution-Profile,Idempotency-Key,X-MTD-CSRF",
		AllowCredentials: false,
	})
}

func envDefault(key, def string) string {
	return envx.Default(key, def)
}

func defaultDataRoot() string {
	if v := os.Getenv("DATA_ROOT"); v != "" {
		return v
	}
	if err := os.MkdirAll("/app/data", 0o755); err == nil {
		return "/app/data"
	}
	if _, err := os.Stat("../backtester/templates"); err == nil {
		return filepath.Clean("../.data")
	}
	return filepath.Clean(".data")
}

// gatewayFiberConfig is the gateway's Fiber configuration.
func gatewayFiberConfig() fiber.Config {
	return fiber.Config{
		// 4096B snapshot_id/cursor(전체 쿼리 16384B)가 핸들러에 닿도록 읽기 버퍼를 넓힌다.
		ReadBufferSize: 32768,
		AppName:        "open-trading-api gateway",
		ReadTimeout:    30 * time.Second,
		// 실시간 시세·호가·투자자 SSE는 장중 내내 열린다. 전역 WriteTimeout을
		// 30초로 두면 heartbeat가 정상이어도 fasthttp가 본문을 강제로 끊어
		// 브라우저가 REST fallback/reconnect를 반복한다. 개별 상류 REST 호출의
		// timeout은 handlers의 HTTP client에서 별도로 제한한다.
		WriteTimeout:          0,
		DisableStartupMessage: false,
	}
}
